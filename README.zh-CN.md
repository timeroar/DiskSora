<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/disksora-dark.svg">
    <img src="docs/readme/disksora-light.svg" width="900" alt="DiskSora">
  </picture>
  <br>
  <strong>看清空间去向，决定哪些文件值得保留。</strong>
</p>

<p align="center">
  <a href="README.md">English</a> &nbsp; / &nbsp; <strong>简体中文</strong>
</p>

<p align="center">
  <a href="https://github.com/timeroar/DiskSora/releases/tag/v0.1.7"><img src="docs/readme/platform.svg" width="414" alt="DiskSora v0.1.7 · Windows x64 · Rust · GPUI Kit · MIT"></a>
</p>

<p align="center">
  <a href="https://github.com/timeroar/DiskSora/releases/download/v0.1.7/DiskSora-0.1.7-x64-setup.exe"><img src="docs/readme/setup-zh-CN.svg" height="40" alt="下载安装版"></a>
  &nbsp;
  <a href="https://github.com/timeroar/DiskSora/releases/download/v0.1.7/DiskSora-0.1.7-windows-x64-portable.zip"><img src="docs/readme/portable-zh-CN.svg" height="40" alt="下载便携版"></a>
</p>

<p align="center">
  <a href="https://disksora.com/">官网</a> · <a href="#功能预览">功能</a> · <a href="#下载与安装">下载</a> · <a href="#版本更新">更新</a> · <a href="#从源码构建">构建</a> · <a href="#项目文档">文档</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/studio-zh-CN-dark.png">
    <img src="docs/readme/studio-zh-CN-light.png" width="900" alt="DiskSora 磁盘占用页，左侧为 Studio 目录树，右侧为旭日图">
  </picture>
</p>

DiskSora 是一款 Windows 桌面工具，可以分析磁盘占用、整理文件和管理软件。启动后默认进入「总览」。第一次使用时，建议先选择工具，扫描一个小目录，核对结果后再决定如何处理。

## 功能预览

下图使用示例数据演示操作，点击可查看对应的实机截图。

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="screenshots/gpui/disk-wide.png"><img src="docs/readme/space-zh-CN.svg" width="400" alt="矩形树图高亮显示占用一半空间的视频目录。"></a>
      <h3>磁盘占用</h3>
      <p>在矩形树图中找出占空间的目录，切换到旭日图，逐层查看子目录的占用比例。</p>
    </td>
    <td width="50%" valign="top">
      <a href="screenshots/gpui/duplicates.png"><img src="docs/readme/duplicates-zh-CN.svg" width="400" alt="两个目录中各有一份 Summit.jpg。"></a>
      <h3>重复文件</h3>
      <p>按哈希比对文件，用参考目录保护原件。相似照片、视频和音乐也可以单独检查。</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="screenshots/gpui/software-updates.png"><img src="docs/readme/updates-zh-CN.svg" width="400" alt="队列中的两个示例应用依次完成更新。"></a>
      <h3>软件更新</h3>
      <p>检查已安装软件的新版本，核对更新队列，跟踪执行进度，按应用查看日志。</p>
    </td>
    <td width="50%" valign="top">
      <a href="screenshots/gpui/quarantine-items.png"><img src="docs/readme/restore-zh-CN.svg" width="400" alt="隔离文件回到原目录。"></a>
      <h3>隔离与还原</h3>
      <p>从快捷方式查找卸载程序，核对残留文件。隔离后的项目可以逐项还原。</p>
    </td>
  </tr>
</table>

在**磁盘占用**目录树中，单击选中，双击进入文件夹，按住 **Ctrl** 可多选。拖动“名称”列右侧的分隔线可调整列宽，双击分隔线恢复自动宽度。悬停在名称上可查看完整路径。按 **Shift+Delete** 并确认后将彻底删除所选项目，跳过回收站。

还可以查找[大文件](screenshots/gpui/big-files.png)、临时文件、空文件和空目录，检查损坏文件、错误扩展名、不良文件名和无效链接。常用的目录、排除项和工具选项可以保存为[扫描预设](screenshots/gpui/preset-editor.png)。

## 下载与安装

从 [v0.1.7](https://github.com/timeroar/DiskSora/releases/tag/v0.1.7) 下载 **Windows x64** 发行包，或查看[最新版本](https://github.com/timeroar/DiskSora/releases/latest)。

- **[安装版](https://github.com/timeroar/DiskSora/releases/download/v0.1.7/DiskSora-0.1.7-x64-setup.exe)**　在首屏选择安装位置、查看许可协议，点击「立即安装」。完成页默认勾选运行 DiskSora 和创建桌面快捷方式。升级时默认沿用原目录。若要更换安装位置，建议先卸载旧版。设置保存在 Windows 用户配置目录，应用标识为 `DiskSora`。
- **[便携版 ZIP](https://github.com/timeroar/DiskSora/releases/download/v0.1.7/DiskSora-0.1.7-windows-x64-portable.zip)**　完整解压到可信且可写的目录，保留同目录的 `DiskSora.portable`，双击 `DiskSora.exe` 即可。也可以运行 `.\DiskSora.exe --portable`。

两种发行包均附带 `NOTICE` 和 `licenses/Sources.zip`，详见[重新构建说明](docs/RELINK.md)。便携版内置更新只替换可执行文件，如需同步更新随附材料，请完整解压新版 ZIP。

两种发行包运行时都会请求管理员权限。v0.1.7 安装包未签名，建议将下载文件的 SHA-256 与 [SHA256SUMS](https://github.com/timeroar/DiskSora/releases/download/v0.1.7/SHA256SUMS) 核对。

## 版本更新

关闭其他 DiskSora 实例，打开 **设置 → 基础设置 → 关于与更新**，点击 **检查 DiskSora 更新**。程序只在你主动检查时查询更高的稳定版本。确认下载后，程序会选择对应的发行包并校验 SHA-256。

- **安装版**会打开安装窗口，确认安装位置后点击「立即安装」。
- **便携版**会替换主程序并重新启动，保留配置和缓存。新版进程启动失败时，程序会尝试恢复旧版。

也可以保留已校验的文件，稍后手动更新。各版本改动见[发布记录](https://github.com/timeroar/DiskSora/releases)。

## 清理前请注意

清理默认使用回收站。永久删除、覆盖原件或创建链接前，请核对路径、参考目录和保留项。软件自带的卸载程序可能直接删除数据，DiskSora 只能还原实际隔离的条目。

<details>
<summary><strong>便携数据、媒体工具与网络访问</strong></summary>

便携模式默认把 `config` 和 `cache` 放在程序旁，自定义缓存路径优先。系统变更、安装追踪、隔离数据和 AI 凭据仍可能保存在便携目录之外。

你可以清理 Exif 信息或优化视频。视频分析和转码需要 FFmpeg 和 FFprobe。发行包未内置这两个程序，可在设置中指定路径或确认下载。

检查更新、下载工具、软件包管理和可选的 AI 分析会访问网络。AI 服务由你配置，发送数据前需要确认。详见[安全与隐私](SECURITY.md)。

</details>

## 从源码构建

<details>
<summary><strong>Windows 构建环境、测试命令和打包步骤</strong></summary>

准备 Git、rustup、Visual Studio 的“使用 C++ 的桌面开发”工作负载和 Windows SDK。在仓库根目录打开 PowerShell。

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal --component rustfmt
cargo +1.100.1-msvc run --locked -p disksora-desktop
```

开发构建默认使用当前用户权限。无法读取 NTFS 索引时，程序会回退到普通目录遍历。

```powershell
cargo +1.100.1-msvc check --workspace --all-targets --locked
cargo +1.100.1-msvc test --workspace --locked
```

另装 Python 3.11 或更高版本及 NSIS 3，启用含 WPF 的 .NET Framework 4.8 并运行 `.\scripts\package-desktop.ps1`，即可在 `dist\disksora-<版本>\` 找到安装包、便携 ZIP 和 `SHA256SUMS`。

</details>

## 项目文档

[贡献指南](CONTRIBUTING.md) · [代码结构](docs/IMPLEMENTATION.md) · [桌面交互与验收](docs/GPUI.md) · [发布流程](docs/RELEASE.md) · [Agent 约束](AGENTS.md)

[行为准则](CODE_OF_CONDUCT.md) · [安全与隐私](SECURITY.md) · [版权声明](NOTICE) · [第三方声明](docs/THIRD_PARTY.md)

作者 **timeroar**。DiskSora 自有代码使用 [MIT 许可](LICENSE)。扫描核心包含修改过的 czkawka_core，软件管理移植并修改了部分 RID-Uninstaller 代码。上游作品保留各自的版权和许可。

<p align="center"><a href="https://github.com/timeroar/DiskSora">timeroar / DiskSora</a> · <a href="https://github.com/timeroar/DiskSora/releases">发布记录</a> · <a href="README.md">English</a></p>
