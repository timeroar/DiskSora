# Clearwell

**Windows x64** · Rust + GPUI Kit · [English](README.md) · [版本下载](https://github.com/timeroar/clearwell/releases)

Clearwell 帮你找出占用磁盘空间的目录、核对重复文件，或检查软件卸载后的残留。扫描结束后，由你选择要处理的项目。

![磁盘占用工作区，左侧按目录查看用量，右侧展示空间分布](screenshots/gpui/disk-wide.png)

## 安装或便携运行

从 [GitHub Releases](https://github.com/timeroar/clearwell/releases/latest) 选择 Windows x64 发行包。访问私有仓库时，请先登录有读取权限的 GitHub 账号。

| 版本 | 启动方式 | 设置和缓存位置 |
| --- | --- | --- |
| 安装版（`*-x64-setup.exe`） | 按向导安装，从开始菜单启动 Clearwell。 | 使用 Windows 用户配置目录，沿用 `dupclean` 应用标识，兼容旧设置。 |
| 便携版（`*-windows-x64-portable.zip`） | 完整解压到可信且可写的目录，保留同目录的 `Clearwell.portable`，双击 `dupclean.exe`。 | 使用程序旁的 `config` 和 `cache` 目录。自定义缓存路径优先。 |

两种发行包运行时都会请求管理员权限。也可以执行 `.\dupclean.exe --portable` 启用便携模式。系统变更、安装追踪、隔离数据和 AI 凭据仍可能保存在便携目录之外。

## 从哪里开始

| 我想做什么 | 入口和操作 |
| --- | --- |
| 找出占用空间的目录 | 从[总览](screenshots/gpui/overview.png)选择卷或文件夹，在目录树、矩形树图和旭日图中定位。 |
| 释放空间 | 查看[大文件](screenshots/gpui/big-files.png)、空文件、空文件夹和临时文件。 |
| 整理照片和媒体 | 按哈希等条件[查找重复文件](screenshots/gpui/duplicates.png)，比较相似图片、视频或相同音乐。 |
| 检查文件 | 检查损坏文件、错误扩展名、不良文件名和无效链接，清理 Exif 或优化视频。 |
| 管理程序 | 在[软件卸载](screenshots/gpui/software-list.png)中检查更新、启动项和残留，追踪安装或从隔离区按项还原。 |
| 重复使用扫描条件 | 在[扫描预设](screenshots/gpui/preset-editor.png)中保存扫描范围、排除项、参考路径和工具选项。 |

**首次使用建议先选一个小目录试扫。** 清理默认使用回收站。永久删除、覆盖原件或创建链接前，请核对路径、参考目录和保留项。软件自带的卸载程序可能直接删除数据，Clearwell 只能还原实际隔离的条目。

视频分析和转码需要 FFmpeg 和 FFprobe。发行包未内置这两个程序，可在设置中指定路径或确认下载。检查更新、下载工具、软件包管理和可选的 AI 分析会访问网络。AI 服务由你配置，发送数据前需要确认。

## 更新 Clearwell

关闭其他 Clearwell 实例，打开 **设置 → 基础设置 → 关于与更新**，点击 **检查 Clearwell 更新**。此处和帮助页都可以打开 [GitHub 仓库](https://github.com/timeroar/clearwell) 和发布记录。

Clearwell 只在你主动检查时查询更高版本的稳定版。确认下载后，程序会选择与当前版本类型匹配的包，使用 `SHA256SUMS` 校验。校验通过后可以立即更新，也可以保留文件稍后手动更新。

- **安装版**会启动安装向导并退出当前程序，按向导完成升级。
- **便携版**会替换主程序并重新启动，保留配置和缓存。新版进程启动失败时，程序会尝试恢复旧版。

## 从源码构建

准备 Git、rustup、Visual Studio 的“使用 C++ 的桌面开发”工作负载和 Windows SDK。在仓库根目录打开 PowerShell。

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal --component rustfmt
cargo +1.100.1-msvc run --locked -p clearwell-desktop
```

开发构建默认使用当前用户权限。无法读取 NTFS 索引时，程序会回退到普通目录遍历。

```powershell
cargo +1.100.1-msvc check --workspace --all-targets --locked
cargo +1.100.1-msvc test --workspace --locked
```

另装 NSIS 3 并运行 `.\scripts\package-desktop.ps1`，即可在 `dist\clearwell-<版本>\` 找到安装包、便携 ZIP 和 `SHA256SUMS`。

## 项目文档

[贡献指南](CONTRIBUTING.md) · [代码结构](docs/IMPLEMENTATION.md) · [桌面交互与验收](docs/GPUI.md) · [发布流程](docs/RELEASE.md) · [第三方声明](docs/THIRD_PARTY.md)

[安全与隐私](SECURITY.md) · [Agent 约束](AGENTS.md)

作者 **timeroar**。Clearwell 自有代码使用 [MIT 许可](LICENSE)。扫描核心包含修改过的 czkawka_core，软件管理移植并修改了部分 RID-Uninstaller 代码。上游作品保留各自的版权和许可。
