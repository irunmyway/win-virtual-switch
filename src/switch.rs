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
    pub fn argument(self, hyperv: bool) -> &'static str {
        match self {
            Self::Development if hyperv => "--apply-wsl-hyperv",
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

    pub fn confirmation(self, hyperv: bool) -> &'static str {
        match self {
            Self::Development if hyperv => "检测到 Docker 使用 Hyper-V 后端。将启用 WSL、虚拟机平台及完整 Hyper-V，并设为自动启动 Hypervisor。重启 Windows 后生效。",
            Self::Development => "启用 WSL 和虚拟机平台，并设为自动启动 Hypervisor。重启 Windows 后生效。",
            Self::Android => "停用虚拟机平台并关闭 Hypervisor 启动。重启后，WSL 2 和 Docker Linux 容器将暂时无法使用。",
        }
    }
}

const WSL: &str = "Microsoft-Windows-Subsystem-Linux";
const PLATFORM: &str = "VirtualMachinePlatform";
const HYPERV: &str = "Microsoft-Hyper-V-All";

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
}

impl WindowsCommands for Windows {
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
}

trait WindowsCommands {
    fn execute(&self, tool: &str, args: &[&str], step: &str) -> Result<String, String>;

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

fn apply(windows: &impl WindowsCommands, mode: Mode, hyperv: bool) -> Result<(), String> {
    let development = mode == Mode::Development;
    let target = Some(if development { "auto" } else { "off" });
    let current = windows.execute("bcdedit.exe", &["/enum", "{current}"], "读取启动配置")?;
    let original = boot_value(&current)?;
    let mut features = Vec::new();
    if development && windows.feature_change(WSL, true)? {
        features.push(WSL);
    }
    if windows.feature_change(PLATFORM, development)? {
        features.push(PLATFORM);
    }
    if development && hyperv {
        let change_hyperv = windows.feature_change(HYPERV, true).map_err(|error| {
            format!(
                "Docker 当前使用 Hyper-V 后端，需要完整 Hyper-V 功能。\nWindows 家庭版请在 Docker 设置中选择 WSL 2 引擎。\n\n{error}"
            )
        })?;
        if change_hyperv {
            features.push(HYPERV);
        }
    }

    if original != target {
        windows.set_boot(target)?;
    }
    let mut changed = Vec::new();
    let change = (|| {
        for feature in features {
            windows.change_feature(feature, development)?;
            changed.push(feature);
        }
        Ok::<_, String>(())
    })();
    if let Err(mut error) = change {
        // Restore only the boot setting we changed. Never remove a user's WSL installation.
        if original != target && windows.set_boot(original).is_err() {
            error.push_str("\n启动配置恢复失败，请重新选择目标模式。");
        }
        if !changed.is_empty() {
            error.push_str(&format!(
                "\n已修改的功能：{}。请重启后重试。",
                changed.join("、")
            ));
        }
        return Err(error);
    }
    Ok(())
}

pub fn run_elevated(mode: Mode, hyperv: bool) -> Result<(), String> {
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
        Windows::new().and_then(|windows| apply(&windows, mode, hyperv))
    };
    unsafe { CloseHandle(guard) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::VecDeque};

    const ENABLED: &str = "State : Enabled\r\n";
    const DISABLED: &str = "State : Disabled\r\n";
    const AUTO: &str = "hypervisorlaunchtype    Auto\r\n";
    const OFF: &str = "hypervisorlaunchtype    Off\r\n";

    struct MockWindows {
        replies: RefCell<VecDeque<Result<String, String>>>,
        commands: RefCell<Vec<String>>,
    }

    impl WindowsCommands for MockWindows {
        fn execute(&self, tool: &str, args: &[&str], _step: &str) -> Result<String, String> {
            self.commands
                .borrow_mut()
                .push(format!("{tool} {}", args.join(" ")));
            self.replies
                .borrow_mut()
                .pop_front()
                .expect("unexpected Windows command")
        }
    }

    fn simulate(
        mode: Mode,
        hyperv: bool,
        replies: &[Result<&str, &str>],
    ) -> (Result<(), String>, Vec<String>) {
        let windows = MockWindows {
            replies: RefCell::new(
                replies
                    .iter()
                    .map(|reply| {
                        reply
                            .as_ref()
                            .map(|value| value.to_string())
                            .map_err(|error| error.to_string())
                    })
                    .collect(),
            ),
            commands: RefCell::new(Vec::new()),
        };
        let result = apply(&windows, mode, hyperv);
        assert!(windows.replies.borrow().is_empty());
        (result, windows.commands.into_inner())
    }

    #[test]
    fn restores_missing_hyperv_for_existing_docker_backend() {
        let (result, commands) = simulate(
            Mode::Development,
            true,
            &[Ok(AUTO), Ok(ENABLED), Ok(ENABLED), Ok(DISABLED), Ok("")],
        );
        result.unwrap();
        assert_eq!(commands.len(), 5);
        assert_eq!(
            commands[3],
            "dism.exe /English /Online /Get-FeatureInfo /FeatureName:Microsoft-Hyper-V-All"
        );
        assert_eq!(
            commands[4],
            "dism.exe /English /Online /NoRestart /Enable-Feature /All /FeatureName:Microsoft-Hyper-V-All"
        );
    }

    #[test]
    fn wsl_mode_restores_its_components_without_requiring_hyperv() {
        let (result, commands) = simulate(
            Mode::Development,
            false,
            &[Ok(OFF), Ok(DISABLED), Ok(DISABLED), Ok(""), Ok(""), Ok("")],
        );
        result.unwrap();
        assert!(!commands.iter().any(|command| command.contains(HYPERV)));
        assert_eq!(
            commands[3],
            "bcdedit.exe /set {current} hypervisorlaunchtype auto"
        );
        assert!(commands[4]
            .ends_with("/Enable-Feature /All /FeatureName:Microsoft-Windows-Subsystem-Linux"));
        assert!(commands[5].ends_with("/Enable-Feature /All /FeatureName:VirtualMachinePlatform"));
    }

    #[test]
    fn unavailable_hyperv_is_reported_before_any_system_change() {
        let (result, commands) = simulate(
            Mode::Development,
            true,
            &[Ok(OFF), Ok(DISABLED), Ok(DISABLED), Err("0x800F080C")],
        );
        let error = result.unwrap_err();
        assert!(error.contains("Windows 家庭版"));
        assert!(error.contains("0x800F080C"));
        assert_eq!(commands.len(), 4);
        assert!(commands
            .iter()
            .all(|command| { command.contains("/enum") || command.contains("/Get-FeatureInfo") }));
    }

    #[test]
    fn pending_disable_of_hyperv_requires_reboot_before_changes() {
        let (result, commands) = simulate(
            Mode::Development,
            true,
            &[
                Ok(OFF),
                Ok(ENABLED),
                Ok(DISABLED),
                Ok("State : Disable Pending"),
            ],
        );
        assert!(result.unwrap_err().contains("请先重启 Windows"));
        assert_eq!(commands.len(), 4);
    }

    #[test]
    fn enabled_or_pending_hyperv_is_not_enabled_twice() {
        for state in [ENABLED, "State : Enable Pending"] {
            let (result, commands) = simulate(
                Mode::Development,
                true,
                &[Ok(AUTO), Ok(ENABLED), Ok(ENABLED), Ok(state)],
            );
            result.unwrap();
            assert_eq!(commands.len(), 4);
        }
    }

    #[test]
    fn android_mode_disables_boot_and_platform_while_keeping_hyperv_installed() {
        let (result, commands) = simulate(
            Mode::Android,
            true,
            &[Ok(AUTO), Ok(ENABLED), Ok(""), Ok("")],
        );
        result.unwrap();
        assert!(!commands
            .iter()
            .any(|command| command.contains(HYPERV) || command.contains(WSL)));
        assert_eq!(
            commands[2],
            "bcdedit.exe /set {current} hypervisorlaunchtype off"
        );
        assert_eq!(commands[3], "dism.exe /English /Online /NoRestart /Disable-Feature /FeatureName:VirtualMachinePlatform");
    }

    #[test]
    fn hyperv_failure_restores_boot_and_reports_completed_changes() {
        for (boot, restore) in [
            (OFF, "bcdedit.exe /set {current} hypervisorlaunchtype off"),
            (
                "identifier {current}",
                "bcdedit.exe /deletevalue {current} hypervisorlaunchtype",
            ),
        ] {
            let (result, commands) = simulate(
                Mode::Development,
                true,
                &[
                    Ok(boot),
                    Ok(ENABLED),
                    Ok(DISABLED),
                    Ok(DISABLED),
                    Ok(""),
                    Ok(""),
                    Err("enable hyperv failed"),
                    Ok(""),
                ],
            );
            let error = result.unwrap_err();
            assert!(error.contains("enable hyperv failed"));
            assert!(error.contains("已修改的功能：VirtualMachinePlatform"));
            assert_eq!(commands.last().unwrap(), restore);
        }
    }

    #[test]
    fn restore_failure_is_reported() {
        let (result, _) = simulate(
            Mode::Development,
            true,
            &[
                Ok(OFF),
                Ok(ENABLED),
                Ok(ENABLED),
                Ok(DISABLED),
                Ok(""),
                Err("enable failed"),
                Err("restore failed"),
            ],
        );
        let error = result.unwrap_err();
        assert!(error.contains("enable failed"));
        assert!(error.contains("启动配置恢复失败"));
    }

    #[test]
    fn boot_write_failure_leaves_windows_features_untouched() {
        let (result, commands) = simulate(
            Mode::Development,
            true,
            &[
                Ok(OFF),
                Ok(DISABLED),
                Ok(DISABLED),
                Ok(DISABLED),
                Err("boot write failed"),
            ],
        );
        assert!(result.unwrap_err().contains("boot write failed"));
        assert_eq!(commands.len(), 5);
    }

    #[test]
    fn repeat_switch_does_not_write_already_matching_settings() {
        let (result, commands) = simulate(Mode::Android, false, &[Ok(OFF), Ok(DISABLED)]);
        result.unwrap();
        assert_eq!(commands.len(), 2);
        let (result, commands) = simulate(
            Mode::Development,
            false,
            &[Ok(AUTO), Ok(ENABLED), Ok(ENABLED)],
        );
        result.unwrap();
        assert_eq!(commands.len(), 3);
    }
}
