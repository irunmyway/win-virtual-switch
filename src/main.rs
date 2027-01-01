#![windows_subsystem = "windows"]

mod docker;
mod paint;
mod status;
mod switch;
mod ui;

use std::ptr::null_mut;
use switch::Mode;
use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::*};

const DEV: u32 = 101;
const ANDROID: u32 = 102;
const REFRESH: u32 = 103;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Platform {
    Checking,
    Enabled,
    Disabled,
    Unknown,
}

impl Platform {
    fn label(self) -> &'static str {
        match self {
            Self::Checking => "虚拟机平台 检测中",
            Self::Enabled => "虚拟机平台 已启用",
            Self::Disabled => "虚拟机平台 已停用",
            Self::Unknown => "虚拟机平台 未知",
        }
    }
}

#[derive(Clone, Copy)]
enum Activity {
    Ready,
    Applying(Mode),
    Applied(Mode),
    Cancelled,
    Failed,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let result = if let Some(argument) = args.next() {
        let Some((mode, hyperv)) = [
            (Mode::Development, false),
            (Mode::Development, true),
            (Mode::Android, false),
        ]
        .into_iter()
        .find(|(mode, hyperv)| argument == mode.argument(*hyperv)) else {
            std::process::exit(2);
        };
        if args.next().is_some() {
            std::process::exit(2);
        }
        switch::run_elevated(mode, hyperv)
    } else {
        ui::run().map_err(String::from)
    };
    if let Err(message) = result {
        unsafe {
            MessageBoxW(
                null_mut(),
                wide(&message).as_ptr(),
                w!("虚拟化模式切换器"),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
        std::process::exit(1);
    }
}
