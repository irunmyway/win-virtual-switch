use crate::{
    docker,
    paint::{self, px, Banner},
    status,
    switch::Mode,
    wide, Activity, Platform, ANDROID, DEV, REFRESH,
};
use std::{
    cell::Cell,
    mem::size_of,
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
    thread,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{
            Diagnostics::Debug::MessageBeep,
            LibraryLoader::GetModuleHandleW,
            Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
        },
        UI::{
            Controls::{DRAWITEMSTRUCT, WM_MOUSELEAVE},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};

const PLATFORM_RESULT: u32 = WM_APP + 1;
const SWITCH_RESULT: u32 = WM_APP + 2;
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const BUTTONS: [u32; 3] = [DEV, ANDROID, REFRESH];

struct Window {
    banners: [Banner; 2],
    hypervisor: Cell<bool>,
    platform: Cell<Platform>,
    activity: Cell<Activity>,
}

impl Window {
    fn busy(&self) -> bool {
        matches!(self.activity.get(), Activity::Applying(_))
    }

    unsafe fn update(&self, hwnd: HWND) {
        for id in BUTTONS {
            let button = GetDlgItem(hwnd, id as i32);
            let available =
                !self.busy() && (id != REFRESH || self.platform.get() != Platform::Checking);
            EnableWindow(button, available as i32);
            InvalidateRect(button, null(), 0);
        }
        InvalidateRect(hwnd, null(), 0);
    }

    unsafe fn refresh(&self, hwnd: HWND) {
        if self.platform.get() == Platform::Checking || self.busy() {
            return;
        }
        self.platform.set(Platform::Checking);
        self.hypervisor.set(status::hypervisor_running());
        self.update(hwnd);
        let address = hwnd as usize;
        thread::spawn(move || {
            let result = match status::platform_enabled() {
                Some(true) => 1,
                Some(false) => 2,
                None => 0,
            };
            PostMessageW(address as HWND, PLATFORM_RESULT, result, 0);
        });
    }

    unsafe fn start(&self, hwnd: HWND, mode: Mode) {
        if self.busy() {
            return;
        }
        let hyperv = if mode == Mode::Development {
            match docker::requires_hyperv() {
                Ok(required) => required,
                Err(error) => {
                    MessageBoxW(
                        hwnd,
                        wide(&error).as_ptr(),
                        w!("无法读取 Docker 设置"),
                        MB_OK | MB_ICONERROR,
                    );
                    return;
                }
            }
        } else {
            false
        };
        let text = format!("{}\n\n要继续切换吗？", mode.confirmation(hyperv));
        let confirm = MessageBoxW(
            hwnd,
            wide(&text).as_ptr(),
            wide(mode.action()).as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        );
        if confirm != IDYES {
            return;
        }
        self.activity.set(Activity::Applying(mode));
        self.update(hwnd);
        UpdateWindow(hwnd);
        match elevate(hwnd, mode, hyperv) {
            Ok(process) => {
                let address = hwnd as usize;
                let handle = process as usize;
                thread::spawn(move || {
                    let process = handle as HANDLE;
                    let mut code = 1;
                    if WaitForSingleObject(process, INFINITE) == WAIT_OBJECT_0 {
                        GetExitCodeProcess(process, &mut code);
                    }
                    CloseHandle(process);
                    PostMessageW(address as HWND, SWITCH_RESULT, code as usize, 0);
                });
            }
            Err(ERROR_CANCELLED) => {
                self.activity.set(Activity::Cancelled);
                self.update(hwnd);
            }
            Err(code) => {
                self.activity.set(Activity::Failed);
                self.update(hwnd);
                let message = format!(
                    "无法启动管理员进程。\n{}",
                    std::io::Error::from_raw_os_error(code as i32)
                );
                MessageBoxW(
                    hwnd,
                    wide(&message).as_ptr(),
                    w!("切换失败"),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
    }
}

unsafe fn elevate(hwnd: HWND, mode: Mode, hyperv: bool) -> Result<HANDLE, u32> {
    let file = std::env::current_exe().map_err(|_| ERROR_FILE_NOT_FOUND)?;
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let argument = wide(mode.argument(hyperv));
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        hwnd,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: path.as_ptr(),
        lpParameters: argument.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    if ShellExecuteExW(&mut request) == 0 {
        return Err(GetLastError());
    }
    if request.hProcess.is_null() {
        return Err(ERROR_INVALID_HANDLE);
    }
    Ok(request.hProcess)
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 => {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            if TrackMouseEvent(&mut tracking) != 0 {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 1);
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe fn place_buttons(hwnd: HWND, dpi: u32) {
    for id in BUTTONS {
        let [x, y, width, height] = paint::bounds(id);
        MoveWindow(
            GetDlgItem(hwnd, id as i32),
            px(x, dpi),
            px(y, dpi),
            px(width, dpi),
            px(height, dpi),
            1,
        );
    }
}

fn frame(dpi: u32) -> (i32, i32) {
    let mut rect = RECT {
        right: px(paint::WIDTH, dpi),
        bottom: px(paint::HEIGHT, dpi),
        ..Default::default()
    };
    unsafe { AdjustWindowRectExForDpi(&mut rect, STYLE, 0, 0, dpi) };
    (rect.right - rect.left, rect.bottom - rect.top)
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Window is owned by run_window and outlives all dispatches on this thread.
    let address = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window;
    let Some(window) = address.as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            paint::window(
                dc,
                client,
                GetDpiForWindow(hwnd),
                &window.banners,
                window.hypervisor.get(),
                window.platform.get(),
                window.activity.get(),
            );
            EndPaint(hwnd, &paint);
        }
        WM_DRAWITEM if lp != 0 && BUTTONS.contains(&(wp as u32)) => {
            let item = &*(lp as *const DRAWITEMSTRUCT);
            let hover = GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) != 0;
            paint::button(item, GetDpiForWindow(hwnd), hover, window.activity.get());
            return 1;
        }
        WM_COMMAND if wp >> 16 == BN_CLICKED as usize && lp != 0 => {
            let id = (wp & 0xffff) as u32;
            if GetDlgItem(hwnd, id as i32) == lp as HWND {
                match id {
                    DEV => window.start(hwnd, Mode::Development),
                    ANDROID => window.start(hwnd, Mode::Android),
                    REFRESH => window.refresh(hwnd),
                    _ => {}
                }
            }
        }
        PLATFORM_RESULT => {
            window.platform.set(match wp {
                1 => Platform::Enabled,
                2 => Platform::Disabled,
                _ => Platform::Unknown,
            });
            window.update(hwnd);
        }
        SWITCH_RESULT => {
            if let Activity::Applying(mode) = window.activity.get() {
                window.activity.set(if wp == 0 {
                    Activity::Applied(mode)
                } else {
                    Activity::Failed
                });
                window.update(hwnd);
                window.refresh(hwnd);
            }
        }
        WM_DPICHANGED => {
            let dpi = (wp & 0xffff) as u32;
            let pos = &*(lp as *const RECT);
            let (width, height) = frame(dpi);
            SetWindowPos(
                hwnd,
                null_mut(),
                pos.left,
                pos.top,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            place_buttons(hwnd, dpi);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_CLOSE if window.busy() => {
            MessageBeep(MB_ICONINFORMATION);
        }
        WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

unsafe fn run_window(window: &Window) -> Result<(), &'static str> {
    let instance = GetModuleHandleW(null());
    let dpi = GetDpiForSystem();
    let icon = |side| {
        LoadImageW(
            instance,
            101usize as _,
            IMAGE_ICON,
            px(side, dpi),
            px(side, dpi),
            LR_SHARED,
        )
    };
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        hInstance: instance,
        hIcon: icon(32),
        hIconSm: icon(16),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: w!("VirtualSwitch.Window.v2"),
        lpfnWndProc: Some(window_proc),
        ..Default::default()
    };
    if RegisterClassExW(&class) == 0 {
        return Err("无法注册主窗口。");
    }
    let (width, height) = frame(dpi);
    let mut work = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
    let x = work.left + ((work.right - work.left - width) / 2).max(0);
    let y = work.top + ((work.bottom - work.top - height) / 2).max(0);
    let hwnd = CreateWindowExW(
        0,
        class.lpszClassName,
        w!("虚拟化模式切换器"),
        STYLE,
        x,
        y,
        width,
        height,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return Err("无法创建主窗口。");
    }
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, window as *const Window as isize);
    let title_color = paint::bgr(paint::BACKGROUND);
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_CAPTION_COLOR as u32,
        (&title_color as *const u32).cast(),
        4,
    );
    let labels = [
        Mode::Development.action(),
        Mode::Android.action(),
        "刷新状态",
    ];
    for (id, label) in BUTTONS.into_iter().zip(labels) {
        let button = CreateWindowExW(
            0,
            w!("BUTTON"),
            wide(label).as_ptr(),
            WS_VISIBLE | WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
            0,
            0,
            0,
            0,
            hwnd,
            id as usize as _,
            instance,
            null(),
        );
        if button.is_null() {
            DestroyWindow(hwnd);
            return Err("无法创建切换按钮。");
        }
        SetWindowSubclass(button, Some(button_proc), 1, 0);
    }
    place_buttons(hwnd, GetDpiForWindow(hwnd));
    window.refresh(hwnd);
    ShowWindow(hwnd, SW_SHOWNORMAL);
    UpdateWindow(hwnd);
    let mut message = MSG::default();
    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
        if message.message == WM_KEYDOWN {
            match message.wParam as u16 {
                VK_F5 => {
                    window.refresh(hwnd);
                    continue;
                }
                VK_ESCAPE => {
                    SendMessageW(hwnd, WM_CLOSE, 0, 0);
                    continue;
                }
                VK_TAB | VK_LEFT | VK_RIGHT => {
                    let backwards = message.wParam as u16 == VK_LEFT
                        || (message.wParam as u16 == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0);
                    let focused = GetFocus();
                    let start = if focused == hwnd { null_mut() } else { focused };
                    let next = GetNextDlgTabItem(hwnd, start, backwards as i32);
                    if !next.is_null() {
                        SetFocus(next);
                    }
                    continue;
                }
                VK_RETURN if GetParent(message.hwnd) == hwnd => {
                    SendMessageW(message.hwnd, BM_CLICK, 0, 0);
                    continue;
                }
                _ => {}
            }
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    Ok(())
}

pub fn run() -> Result<(), &'static str> {
    let _drawing = paint::Drawing::start()?;
    let window = Window {
        banners: [
            Banner::load(include_bytes!("../assets/terminal.png"))?,
            Banner::load(include_bytes!("../assets/android.png"))?,
        ],
        hypervisor: Cell::new(false),
        platform: Cell::new(Platform::Unknown),
        activity: Cell::new(Activity::Ready),
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| "无法初始化窗口环境。")?;
        let result = run_window(&window);
        CoUninitialize();
        result
    }
}
