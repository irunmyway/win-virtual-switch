use std::{
    ffi::OsString,
    io,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::Command,
    ptr::null,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS_REBOOT_REQUIRED,
        },
        System::{
            SystemInformation::GetSystemDirectoryW,
            Threading::{CreateMutexW, CREATE_NO_WINDOW},
        },
        UI::Shell::IsUserAnAdmin,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Development,
    Android,
}

impl Mode {
    pub fn argument(self) -> &'static str {
        match self {
            Self::Development => "--apply-wsl",
            Self::Android => "--apply-android",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Development => "WSL 2 / Docker",
            Self::Android => "安卓模拟器",
        }
    }

    pub fn action(self) -> &'static str {
        match self {
            Self::Development => "切换到开发模式",
            Self::Android => "切换到模拟器模式",
        }
    }

    pub fn confirmation(self) -> &'static str {
        match self {
            Self::Development => "启用 WSL 和虚拟机平台，并设为自动启动 Hypervisor。重启 Windows 后生效。",
            Self::Android => "停用虚拟机平台并关闭 Hypervisor 启动。重启后，WSL 2 和 Docker Linux 容器将暂时无法使用。",
        }
    }
}

const WSL: &str = "Microsoft-Windows-Subsystem-Linux";
const PLATFORM: &str = "VirtualMachinePlatform";

struct Windows {
    directory: PathBuf,
}

impl Windows {
    fn new() -> Result<Self, String> {
        let mut buffer = [0u16; 32768];
        let length =
            unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if length == 0 || length >= buffer.len() {
            return Err("无法定位 Windows 系统目录。".into());
        }
        Ok(Self {
            directory: OsString::from_wide(&buffer[..length]).into(),
        })
    }

    fn execute(&self, tool: &str, args: &[&str], step: &str) -> Result<String, String> {
        let out = Command::new(self.directory.join(tool))
            .current_dir(&self.directory)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|err| format!("{step}失败，{err}"))?;
        let code = out.status.code().unwrap_or(-1) as u32;
        let text = String::from_utf8_lossy(&out.stdout);
        if code == 0 || (tool == "dism.exe" && code == ERROR_SUCCESS_REBOOT_REQUIRED) {
            return Ok(text.into_owned());
        }
        let mut message = format!("{step}失败（{tool}，0x{code:08X}）。");
        if tool == "dism.exe" {
            if let Some((_, details)) = text.split_once("Error:") {
                message.push_str("\n\nDISM ");
                message.extend(details.trim().chars().take(500));
            }
        } else {
            message.push_str(&format!("\n{}", io::Error::from_raw_os_error(code as i32)));
        }
        Err(message)
    }

    fn feature_change(&self, feature: &str, enable: bool) -> Result<bool, String> {
        let name = format!("/FeatureName:{feature}");
        let output = self.execute(
            "dism.exe",
            &["/English", "/Online", "/Get-FeatureInfo", &name],
            &format!("读取 {feature}"),
        )?;
        needs_change(&output, enable)
    }

    fn change_feature(&self, feature: &str, enable: bool) -> Result<(), String> {
        let mut args = vec!["/English", "/Online", "/NoRestart"];
        if enable {
            args.extend(["/Enable-Feature", "/All"]);
        } else {
            args.push("/Disable-Feature");
        }
        let name = format!("/FeatureName:{feature}");
        args.push(&name);
        self.execute("dism.exe", &args, &format!("设置 {feature}"))?;
        Ok(())
    }

    fn set_boot(&self, value: Option<&str>) -> Result<(), String> {
        let mut args = vec!["/set", "{current}", "hypervisorlaunchtype"];
        if let Some(value) = value {
            args.push(value);
        } else {
            args[0] = "/deletevalue";
        }
        self.execute("bcdedit.exe", &args, "设置 Hypervisor 启动方式")?;
        Ok(())
    }
}

fn needs_change(output: &str, enable: bool) -> Result<bool, String> {
    let state = output
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.trim() == "State")
        .map(|(_, value)| value.trim());
    match state {
        Some("Enabled") => Ok(!enable),
        Some("Disabled" | "Disabled with Payload Removed") => Ok(enable),
        Some("Enable Pending") if enable => Ok(false),
        Some("Disable Pending") if !enable => Ok(false),
        Some("Enable Pending" | "Disable Pending") => {
            Err("上次更改尚未完成，请先重启 Windows。".into())
        }
        _ => Err("无法识别 Windows 功能状态，请在“启用或关闭 Windows 功能”中检查。".into()),
    }
}

fn boot_value(output: &str) -> Result<Option<&'static str>, String> {
    for line in output.lines() {
        let mut parts = line.split_whitespace();
        if parts
            .next()
            .is_some_and(|key| key.eq_ignore_ascii_case("hypervisorlaunchtype"))
        {
            return match parts
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "off" => Ok(Some("off")),
                "auto" => Ok(Some("auto")),
                _ => Err("无法识别当前 Hypervisor 启动设置。".into()),
            };
        }
    }
    Ok(None)
}

fn apply(windows: &Windows, mode: Mode) -> Result<(), String> {
    let development = mode == Mode::Development;
    let target = Some(if development { "auto" } else { "off" });
    let current = windows.execute("bcdedit.exe", &["/enum", "{current}"], "读取启动配置")?;
    let original = boot_value(&current)?;
    let enable_wsl = development && windows.feature_change(WSL, true)?;
    let change_platform = windows.feature_change(PLATFORM, development)?;

    if original != target {
        windows.set_boot(target)?;
    }
    let mut wsl_changed = false;
    let change = (|| {
        if enable_wsl {
            windows.change_feature(WSL, true)?;
            wsl_changed = true;
        }
        if change_platform {
            windows.change_feature(PLATFORM, development)?;
        }
        Ok::<_, String>(())
    })();
    if let Err(mut error) = change {
        // Restore only the boot setting we changed. Never remove a user's WSL installation.
        if original != target && windows.set_boot(original).is_err() {
            error.push_str("\n启动配置恢复失败，请重新选择目标模式。");
        }
        if wsl_changed {
            error.push_str("\nWSL 组件已启用。请重启后重试。");
        }
        return Err(error);
    }
    Ok(())
}

pub fn run_elevated(mode: Mode) -> Result<(), String> {
    if unsafe { IsUserAnAdmin() } == 0 {
        return Err("请从切换器窗口选择模式并允许管理员权限。".into());
    }
    // Serialize changes across copies of this program in the same login session.
    let guard = unsafe { CreateMutexW(null(), 0, w!("Local\\VirtualSwitch.ChangeMode.v2")) };
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if guard.is_null() {
        return Err("无法检查切换任务是否正在运行。".into());
    }
    let result = if exists {
        Err("已有切换任务正在运行，请等待完成。".into())
    } else {
        Windows::new().and_then(|windows| apply(&windows, mode))
    };
    unsafe { CloseHandle(guard) };
    result
}
