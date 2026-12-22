# Windows x64 发布清单

发布维护者为 timeroar。仓库默认不会自动公开版本。当前使用 GPUI Kit 客户端，同一个 MSVC 构建同时生成安装包和便携包。

## 本地打包

准备 [README 中的构建环境](../README.md)、Windows SDK 中的 `mt.exe` 和 NSIS 3。在 PowerShell 中执行以下命令。

```powershell
.\scripts\package-desktop.ps1
Get-Content .\dist\clearwell-0.1.0\SHA256SUMS
Get-FileHash .\dist\clearwell-0.1.0\Clearwell-* -Algorithm SHA256
```

示例使用 0.1.0。脚本从工作区读取版本，可传入 `-Tag v0.1.0` 强制匹配。产物位于 `dist\clearwell-<版本>\`。

| 文件 | 用途 |
| --- | --- |
| `Clearwell-<版本>-x64-setup.exe` | NSIS 安装包，注册开始菜单快捷方式和系统卸载入口 |
| `Clearwell-<版本>-windows-x64-portable.zip` | 便携包，解压后运行 `.\dupclean.exe --portable` |
| `SHA256SUMS` | 两份产物的 SHA-256 |

打包脚本只调整暂存副本的提权清单，并回读验证管理员权限与 PerMonitorV2。两种交付形式使用同一组程序和许可文件。修改程序签名或重新封装后必须重新生成校验值。

## 首次公开前

- [ ] 检查待公开的源文件、历史提交、提交邮箱、日志和图片。仅公开源码快照时，在全新目录解压经核对的源码包并初始化新仓库，避免携带内部历史。
- [ ] 依照[第三方声明](THIRD_PARTY.md)完成依赖分发审查，补齐对应源码、构建材料和必要的通知。核实仓库私密报告渠道。
- [ ] 运行[贡献指南](../CONTRIBUTING.md)中的测试和桌面回归，记录跳过项。按[交互清单](GPUI.md)验证 Windows 10/11 的小窗口、缩放、多语言、整卷扫描、停止、文件保护和配置兼容。
- [ ] 在可还原的 Windows 虚拟机验证全新安装、升级、快捷方式、卸载后用户数据保留、便携启动及提权。单独核验真实第三方卸载、软件更新、重启提示和隔离还原。
- [ ] 本机 Rust 编译产物可能含用户名与构建路径。使用干净的构建环境生成对外版本，检查程序内的路径、调试信息和密钥后再上传。
- [ ] 确认正式仓库后，按需在 `crates/dupclean-engine/src/app_update.rs` 设置 `GITHUB_REPO` 为 `Some("owner/repo")` 并重新编译。默认 `None` 不会查找远程版本。

## 草稿发布

只有维护者确认上述事项后，才将仓库变量 `CLEARWELL_RELEASE_ENABLED` 设置为 `true`，并由受信任的维护者创建与工作区版本匹配的 `v<版本>` 标签。[工作流](../.github/workflows/release.yml)使用 Windows runner 构建、校验并上传到 GitHub Release 草稿。正式公开前再次复核文件、签名、哈希与版本说明。
