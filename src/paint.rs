use crate::{switch::Mode, Activity, Platform, ANDROID, DEV, REFRESH};
use std::ptr::null_mut;
use windows::core::{IUnknown, Interface};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::RECT,
        Graphics::{Gdi::*, GdiPlus as gp},
        UI::{
            Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
            Shell::SHCreateMemStream,
        },
    },
};

pub const WIDTH: i32 = 680;
pub const HEIGHT: i32 = 442;
pub const BACKGROUND: u32 = 0xf4f7fc;
const INK: u32 = 0x15243e;
const MUTED: u32 = 0x52657f;
const WHITE: u32 = 0xffffff;
const BLUE: u32 = 0x315fea;
const TEAL: u32 = 0x007f6d;
const SOLID: u32 = 0xff000000;
const CARD_Y: i32 = 68;

pub fn bounds(id: u32) -> [i32; 4] {
    match id {
        DEV => [45, 320, 266, 44],
        ANDROID => [369, 320, 266, 44],
        _ => [556, 395, 100, 34],
    }
}

pub fn px(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}

pub fn bgr(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}

pub struct Drawing(usize);

impl Drawing {
    pub fn start() -> Result<Self, &'static str> {
        unsafe {
            let input = gp::GdiplusStartupInput {
                GdiplusVersion: 1,
                SuppressExternalCodecs: 1,
                ..Default::default()
            };
            let mut token = 0;
            if gp::GdiplusStartup(&mut token, &input, null_mut()) != gp::Ok {
                return Err("无法启动 Windows 绘图服务。");
            }
            Ok(Self(token))
        }
    }
}

impl Drop for Drawing {
    fn drop(&mut self) {
        unsafe { gp::GdiplusShutdown(self.0) };
    }
}

pub struct Banner {
    image: *mut gp::GpImage,
    // GDI+ may read the stream until the bitmap is disposed.
    _stream: IUnknown,
}

impl Banner {
    pub fn load(png: &[u8]) -> Result<Self, &'static str> {
        unsafe {
            let stream = SHCreateMemStream(png.as_ptr(), png.len() as u32);
            if stream.is_null() {
                return Err("无法加载内置插画。");
            }
            let stream = IUnknown::from_raw(stream);
            let mut bitmap = null_mut();
            if gp::GdipCreateBitmapFromStream(stream.as_raw(), &mut bitmap) != gp::Ok {
                return Err("无法读取内置插画。");
            }
            Ok(Self {
                image: bitmap.cast(),
                _stream: stream,
            })
        }
    }
}

impl Drop for Banner {
    fn drop(&mut self) {
        unsafe { gp::GdipDisposeImage(self.image) };
    }
}

// Keep GDI+ shapes and ClearType labels on one back buffer for flicker-free redraws.
struct Canvas {
    dc: HDC,
    graphics: *mut gp::GpGraphics,
    dpi: u32,
}

impl Canvas {
    unsafe fn draw(target: HDC, rect: RECT, dpi: u32, bg: u32, draw: impl FnOnce(&Self)) {
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        if width <= 0 || height <= 0 {
            return;
        }
        let dc = CreateCompatibleDC(target);
        let bitmap = CreateCompatibleBitmap(target, width, height);
        let previous = SelectObject(dc, bitmap);
        let mut graphics = null_mut();
        if gp::GdipCreateFromHDC(dc, &mut graphics) == gp::Ok {
            let scale = dpi as f32 / 96.0;
            gp::GdipSetPageUnit(graphics, gp::UnitPixel);
            gp::GdipScaleWorldTransform(graphics, scale, scale, gp::MatrixOrderPrepend);
            gp::GdipSetSmoothingMode(graphics, gp::SmoothingModeAntiAlias);
            gp::GdipSetPixelOffsetMode(graphics, gp::PixelOffsetModeHalf);
            gp::GdipSetInterpolationMode(graphics, gp::InterpolationModeHighQualityBicubic);
            gp::GdipGraphicsClear(graphics, SOLID | bg);
            SetBkMode(dc, TRANSPARENT as i32);
            draw(&Self { dc, graphics, dpi });
            gp::GdipDeleteGraphics(graphics);
            BitBlt(target, 0, 0, width, height, dc, 0, 0, SRCCOPY);
        }
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }

    fn rounded(&self, bounds: [i32; 4], radius: i32, argb: u32) {
        let [x, y, width, height] = bounds;
        let diameter = radius * 2;
        let right = x + width - diameter;
        let bottom = y + height - diameter;
        unsafe {
            let mut path = null_mut();
            gp::GdipCreatePath(gp::FillModeWinding, &mut path);
            for (left, top, angle) in [
                (x, y, 180.),
                (right, y, 270.),
                (right, bottom, 0.),
                (x, bottom, 90.),
            ] {
                gp::GdipAddPathArcI(path, left, top, diameter, diameter, angle, 90.);
            }
            gp::GdipClosePathFigure(path);
            let mut brush = null_mut();
            gp::GdipCreateSolidFill(argb, &mut brush);
            gp::GdipFillPath(self.graphics, brush.cast(), path);
            gp::GdipDeleteBrush(brush.cast());
            gp::GdipDeletePath(path);
        }
    }

    fn text(&self, area: [i32; 4], value: &str, size: i32, bold: bool, rgb: u32, align: u32) {
        let [x, y, width, height] = area;
        let mut rect = RECT {
            left: px(x, self.dpi),
            top: px(y, self.dpi),
            right: px(x + width, self.dpi),
            bottom: px(y + height, self.dpi),
        };
        let font_name = if value.is_ascii() {
            w!("Segoe UI")
        } else {
            w!("Microsoft YaHei UI")
        };
        let weight = if bold { FW_BOLD } else { FW_NORMAL };
        let value: Vec<u16> = value.encode_utf16().collect();
        unsafe {
            gp::GdipFlush(self.graphics, gp::FlushIntentionSync);
            let font = CreateFontW(
                -px(size, self.dpi),
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                font_name,
            );
            let previous = SelectObject(self.dc, font);
            SetTextColor(self.dc, bgr(rgb));
            DrawTextW(
                self.dc,
                value.as_ptr(),
                value.len() as i32,
                &mut rect,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | align,
            );
            SelectObject(self.dc, previous);
            DeleteObject(font);
        }
    }

    fn glyph(&self, area: [i32; 4], glyph: u16, size: i32, color: u32) {
        let [x, y, width, height] = area;
        let mut rect = RECT {
            left: px(x, self.dpi),
            top: px(y, self.dpi),
            right: px(x + width, self.dpi),
            bottom: px(y + height, self.dpi),
        };
        unsafe {
            gp::GdipFlush(self.graphics, gp::FlushIntentionSync);
            let font = CreateFontW(
                -px(size, self.dpi),
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                w!("Segoe MDL2 Assets"),
            );
            let previous = SelectObject(self.dc, font);
            SetTextColor(self.dc, bgr(color));
            DrawTextW(
                self.dc,
                &glyph,
                1,
                &mut rect,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
            );
            SelectObject(self.dc, previous);
            DeleteObject(font);
        }
    }

    fn card(&self, x: i32, mode: Mode, illustration: &Banner) {
        let y = CARD_Y;
        self.rounded([x - 3, y + 2, 314, 319], 20, 0x05163775);
        self.rounded([x - 1, y + 2, 310, 317], 17, 0x09163775);
        self.rounded([x, y, 308, 316], 16, 0xffd9e3f1);
        self.rounded([x + 1, y + 1, 306, 314], 15, 0xffffffff);
        unsafe {
            gp::GdipDrawImageRectI(self.graphics, illustration.image, x + 1, y + 1, 306, 132);
        }
        let (line1, line2) = match mode {
            Mode::Development => (
                "启用 Linux 和 Docker 所需组件，",
                "兼容 WSL 2 / Hyper-V 两种后端。",
            ),
            Mode::Android => (
                "关闭虚拟机平台和 Hypervisor，",
                "让模拟器直接使用硬件虚拟化。",
            ),
        };
        self.text(
            [x + 22, y + 148, 266, 30],
            mode.title(),
            21,
            true,
            INK,
            DT_LEFT,
        );
        self.text([x + 22, y + 186, 266, 22], line1, 14, false, MUTED, DT_LEFT);
        self.text([x + 22, y + 209, 266, 22], line2, 14, false, MUTED, DT_LEFT);
    }

    fn indicator(&self, x: i32, value: &str, enabled: bool) {
        let color = if enabled { 0x079775 } else { 0x8899b2 };
        self.rounded([x, 25, 16, 16], 8, 0x18000000 | color);
        self.rounded([x + 4, 29, 8, 8], 4, SOLID | color);
        self.text([x + 22, 19, 129, 28], value, 13, false, MUTED, DT_LEFT);
    }
}

pub unsafe fn window(
    dc: HDC,
    rect: RECT,
    dpi: u32,
    pictures: &[Banner; 2],
    hypervisor: bool,
    platform: Platform,
    activity: Activity,
) {
    Canvas::draw(dc, rect, dpi, BACKGROUND, |c| {
        c.text([25, 12, 260, 42], "选择运行模式", 24, true, INK, DT_LEFT);
        let hv = if hypervisor {
            "Hypervisor 运行中"
        } else {
            "Hypervisor 未运行"
        };
        c.indicator(365, hv, hypervisor);
        c.indicator(523, platform.label(), platform == Platform::Enabled);
        c.card(24, Mode::Development, &pictures[0]);
        c.card(348, Mode::Android, &pictures[1]);
        let (icon, color, note) = match activity {
            Activity::Ready => (0xe946, MUTED, "切换需要管理员权限，重启 Windows 后生效。"),
            Activity::Applying(_) => (0xe916, BLUE, "正在应用系统设置，请稍候…"),
            Activity::Applied(Mode::Development) => {
                (0xe73e, TEAL, "已设置开发模式，请重启 Windows。")
            }
            Activity::Applied(Mode::Android) => {
                (0xe73e, TEAL, "已设置模拟器模式，请重启 Windows。")
            }
            Activity::Cancelled => (0xe946, MUTED, "已取消切换。"),
            Activity::Failed => (0xe7ba, 0xac4230, "切换未完成，请检查错误信息后重试。"),
        };
        c.glyph([24, 395, 20, 34], icon, 16, color);
        c.text([52, 395, 495, 34], note, 13, false, color, DT_LEFT);
    });
}

pub unsafe fn button(item: &DRAWITEMSTRUCT, dpi: u32, hover: bool, activity: Activity) {
    let id = item.CtlID;
    let disabled = item.itemState & ODS_DISABLED != 0;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let focus = item.itemState & ODS_FOCUS != 0;
    let background = if id == REFRESH { BACKGROUND } else { WHITE };
    Canvas::draw(item.hDC, item.rcItem, dpi, background, |c| {
        if id == REFRESH {
            if hover || focus {
                c.rounded([0, 0, 100, 34], 8, 0xffe3ebfa);
            }
            let color = if disabled {
                0x8593a7
            } else if pressed {
                BLUE
            } else {
                0x3b577a
            };
            c.glyph([7, 0, 23, 34], 0xe72c, 14, color);
            c.text([33, 0, 62, 34], "刷新状态", 13, false, color, DT_LEFT);
            return;
        }
        let (mode, base, hot, down) = if id == DEV {
            (Mode::Development, BLUE, 0x244fdb, 0x1c40bd)
        } else {
            (Mode::Android, TEAL, 0x006f5f, 0x005a4e)
        };
        let active = matches!(activity,Activity::Applying(target) if target == mode);
        let color = if disabled {
            if active {
                base
            } else {
                0x8998ac
            }
        } else if pressed {
            down
        } else if hover {
            hot
        } else {
            base
        };
        if focus && !disabled {
            c.rounded([0, 0, 266, 44], 11, SOLID | color);
            c.rounded([1, 1, 264, 42], 10, SOLID | WHITE);
        }
        c.rounded([2, 2, 262, 40], 9, SOLID | color);
        let text = if active {
            "正在切换…"
        } else {
            mode.action()
        };
        c.text([4, 0, 258, 44], text, 15, true, WHITE, DT_CENTER);
        if !disabled {
            c.glyph([224, 0, 30, 44], 0xe72a, 16, WHITE);
        }
    });
}
