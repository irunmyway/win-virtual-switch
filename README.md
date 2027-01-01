# Virtual Switch

**虚拟化模式切换器**，一个面向 Windows 的轻量 Rust 桌面程序，用来在 WSL 2 / Docker Linux 开发环境和安卓模拟器之间切换虚拟化配置。

![Virtual Switch 界面预览](docs/preview.png)

## 两种模式

| 模式 | `Microsoft-Windows-Subsystem-Linux` | `VirtualMachinePlatform` | `Microsoft-Hyper-V-All` | `hypervisorlaunchtype` |
| --- | --- | --- | --- | --- |
| WSL 2 / Docker Linux | 启用 | 启用 | Docker 使用 Hyper-V 后端时启用 | `auto` |
| 安卓模拟器 | 保持原状 | 停用 | 保持原状 | `off` |

从 v2.0.1 起，点击开发模式时会读取当前用户的 Docker 后端设置。Docker 使用 Hyper-V 后端时，确认框会说明需要启用完整 Hyper-V，程序会检查并补齐该功能。Windows 家庭版缺少完整 Hyper-V 功能时，会在更改启动配置和 Windows 功能前提示在 Docker 设置中选择 WSL 2 引擎。

支持读取 `%APPDATA%/Docker/settings-store.json` 和旧版 `settings.json`，兼容 `WslEngineEnabled` 与 `wslEngineEnabled` 字段。读取结果会随切换请求传递给管理员进程。设置文件和后端字段尚未创建时，按 WSL 2 处理。已存在的设置文件读取或解析失败时，会显示错误并停止本次开发模式切换。

安卓模拟器模式适合依赖硬件虚拟化直接运行模拟器的环境。它会保留 WSL 可选功能本身，但停用虚拟机平台并关闭 Hypervisor 启动。切回 WSL 2 / Docker Linux 模式并重启前，WSL 2 发行版和 Docker Linux 容器无法使用。

程序启动后会显示当前启动中的 Hypervisor 状态，以及 `VirtualMachinePlatform` 的 Windows 功能状态。功能更改可能在重启前处于挂起状态，切换完成后需要重启 Windows。

## 下载

前往 [GitHub Releases](https://github.com/irunmyway/win-virtual-switch/releases/latest) 下载 Windows x64 便携版，下载后直接运行 `虚拟化模式切换器.exe`。

## 使用

1. 运行 `虚拟化模式切换器.exe`，无需安装，也不需要单独安装 .NET。
2. 确认顶部状态，点击「切换到开发模式」或「切换到模拟器模式」。
3. 阅读变更说明并确认，在 Windows UAC 提示中允许管理员权限。
4. 看到完成提示后重启 Windows，让启动项和功能变更生效。

按 `F5` 可以刷新状态，按 `Esc` 关闭窗口。切换进行中会暂时禁用按钮。

程序只修改上表列出的 Windows 功能和当前启动项中的 `hypervisorlaunchtype`。它不会卸载 Linux 发行版、删除 Docker 数据或更改固件中的 CPU 虚拟化开关。部分安卓模拟器也能运行在 Hypervisor 上，是否适用取决于具体模拟器。

## 系统要求

- Windows 10 或 Windows 11，x64。
- Docker Hyper-V 后端需要提供完整 Hyper-V 功能的 Windows 版本，例如专业版或企业版。Windows 家庭版可使用 Docker WSL 2 后端。
- 切换设置时需要 UAC 管理员权限。普通查看状态不需要提升整个界面。
- 切换完成后需要重启 Windows。固件中的 Intel VT-x / AMD-V 需要已开启。

## 从源码构建

`src/` 中的全部界面逻辑使用 Rust 和 Windows 原生窗口、GDI+ 绘图接口实现，不依赖 WebView。运行时不需要第三方 DLL 或运行时安装包。

要求 Rust stable 的 `x86_64-pc-windows-gnu` 工具链和可用的资源编译工具：

```powershell
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

`build.rs` 默认调用 PATH 中的 `windres`。如果使用 Windows SDK 的 `rc.exe` 和 `cvtres.exe`，可设置 `RC` 和 `CVTRES` 环境变量后执行相同的 Cargo 命令。

发布构建启用 LTO、体积优化和符号剥离。生成的程序位于 `target/x86_64-pc-windows-gnu/release/virtual-switch.exe`。本仓库不提交 `target/`、`outputs/` 或 `work/`，发布用的 EXE 应作为 Release 附件上传。

### 目录

| 路径 | 内容 |
| --- | --- |
| `src/main.rs` | 入口、模式状态与错误提示 |
| `src/ui.rs` | 窗口、按钮、管理员提权与后台状态刷新 |
| `src/paint.rs` | 双缓冲 GDI+ 绘制、卡片和按钮样式 |
| `src/switch.rs` | DISM 功能切换、BCD 启动项设置与失败恢复 |
| `src/docker.rs` | Docker 当前用户设置读取与 Hyper-V 后端识别 |
| `src/status.rs` | CPU Hypervisor 标志与 WMI 状态查询 |
| `assets/` | 图标、模式插画及 `art.py` 生成脚本 |
| `docs/preview.png` | 界面预览图 |

重新生成图标和插画需要 Python 与 Pillow：

```powershell
python assets/art.py
```

运行回归测试使用相同的 Windows Rust 工具链和资源编译工具。

```powershell
cargo test --target x86_64-pc-windows-gnu
```

测试覆盖 Docker 设置兼容性、Hyper-V 依赖补齐、家庭版缺失功能、挂起的功能变更以及失败后的启动配置恢复。系统切换测试使用模拟命令执行器。

## 说明

- 生成的 EXE 当前未进行代码签名，首次下载时 Windows 可能显示未知发布者提示。
