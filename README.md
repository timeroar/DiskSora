# Clearwell

**Windows 磁盘空间分析、文件整理与软件管理工具**　·　Rust + GPUI Kit　·　[MIT](LICENSE)

在同一个窗口里找出占空间的目录，核对重复文件，或检查已卸载软件留下的文件。分析和执行分开，扫描结束后由你选择要处理的项目。

![磁盘占用工作区，左侧按目录查看用量，右侧展示空间分布](screenshots/gpui/disk-wide.png)

## 从哪里开始

| 我想做什么 | 入口 | 操作 |
| --- | --- | --- |
| 找到磁盘占用大户 | [总览](screenshots/gpui/overview.png) → 磁盘占用 | 选择卷或文件夹，在目录树和矩形树图、旭日图之间定位 |
| 释放空间 | [大文件](screenshots/gpui/big-files.png) | 查看同一范围的大文件、空文件、空文件夹与临时文件 |
| 整理照片和媒体 | [清理重复](screenshots/gpui/duplicates.png) | 按哈希等条件查重，比较相似图片、视频或相同音乐 |
| 检查文件 | 修复与检查、媒体处理 | 查损坏文件、错误扩展名、不良文件名和无效链接，清理 Exif 或优化视频 |
| 管理程序 | [软件卸载](screenshots/gpui/software-list.png) | 检查更新、启动项、残留和安装追踪，在隔离区按项还原 |
| 重复使用一套条件 | [设置 → 扫描预设](screenshots/gpui/preset-editor.png) | 保存扫描范围、排除项、参考路径和工具选项 |

**首次使用请先选一个小目录试扫。** 清理默认使用回收站。执行前核对路径、参考目录和保留项，特别是永久删除、覆盖原件和创建链接时。软件自带的卸载程序可能直接移除数据，隔离区只可还原 Clearwell 实际隔离的条目。

## 运行

开发和验证目标为 Windows x64。当前源码可自行编译，公开发行前的待验收项见[发布说明](docs/RELEASE.md)。

- **便携包**　完整解压到自己可写且可信的目录，执行 `.\dupclean.exe --portable`。直接双击使用常规用户配置。
- **安装包**　安装后从开始菜单启动 Clearwell。打包版运行时请求管理员权限，开发构建默认使用当前用户权限。NTFS 索引不可用时会尝试普通目录遍历。
- **可选工具**　视频分析和转码需要 FFmpeg、FFprobe。在设置中指定路径或确认下载。发行包不含这两个程序。

常规配置沿用 `dupclean` 标识，便于读取已有设置。便携模式把通用配置和默认缓存放到程序旁的 `config` 和 `cache`，已指定的缓存目录优先。便携模式不会隔离系统变更、安装追踪、隔离数据或 AI 凭据。

检查更新、下载工具、软件包管理和可选 AI 分析会涉及网络访问。AI 分析需自行配置服务，并在发送前确认。详见[安全与隐私](SECURITY.md)。

## 从源码构建

准备 Git、Rustup、Visual Studio C++ 桌面开发工具和 Windows SDK。在仓库根目录打开 PowerShell。

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal --component rustfmt
cargo +1.100.1-msvc run --locked -p clearwell-desktop
```

```powershell
cargo +1.100.1-msvc check --workspace --all-targets --locked
cargo +1.100.1-msvc test --workspace --locked
```

需要生成安装包和便携包时，另装 NSIS 3 并运行 `.\scripts\package-desktop.ps1`。构建产物在 `dist\clearwell-<版本>\`。

## 参与开发

[贡献指南](CONTRIBUTING.md) · [代码结构](docs/IMPLEMENTATION.md) · [桌面交互与验收](docs/GPUI.md) · [Agent 约束](AGENTS.md) · [发布流程](docs/RELEASE.md)

作者 **timeroar**。Clearwell 自有代码使用 [MIT 许可](LICENSE)。扫描核心包含修改过的 czkawka_core，软件管理移植并修改了部分 RID-Uninstaller 代码。上游作品保留各自的版权和许可，详见[第三方声明](docs/THIRD_PARTY.md)。
