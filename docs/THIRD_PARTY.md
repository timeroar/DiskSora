# 第三方代码与资源

[仓库 MIT 许可](../LICENSE)适用于 timeroar 的 Clearwell 自有代码。上游代码、素材与外部程序按各自条款使用。

| 来源 | 使用范围与变更 | 声明 |
| --- | --- | --- |
| [Czkawka](https://github.com/qarmin/czkawka) · Rafał Mikrut | `czkawka_core` 12.0.2，本地补丁包含暂停、实时结果、云文件和缓存路径处理。上游修订见 [.cargo_vcs_info.json](../third_party/czkawka_core/.cargo_vcs_info.json) | [MIT](../third_party/czkawka_core/LICENSE_MIT) · [测试素材 CC BY 4.0](../third_party/czkawka_core/LICENSE_CC_BY_4_TEST_FILES) |
| [RID-Uninstaller](https://github.com/Buggo404/RID-Uninstaller) · Buggo404 | 从 0.2.0 的 `a11e5d0` 移植并修改卸载核心与命令行。文件范围和参考模块见移植记录 | [MIT 与移植记录](../crates/clearwell-uninstall/NOTICE) |
| GPUI Kit 1.0.0、GPUI 0.3.0、gpui-fast 0.1.24 | 桌面组件与渲染 | [Apache-2.0](../licenses/GPUI-Apache-2.0.txt) |
| Lucide 与 Feather | GPUI Kit 图标资源 | [图标版权及许可](../licenses/Lucide.txt) |
| [rawler](https://github.com/dnglab/dnglab) 0.7.2 | czkawka_core 引入的 RAW 图像处理依赖 | [LGPL-2.1](../licenses/rawler-LGPL-2.1.txt) |
| FFmpeg、FFprobe | 可选外部进程，用户另行配置或下载 | 以所选构建附带的许可为准，安装包和便携包未捆绑 |

## 更新依赖时

以上是重点组件清单。完整锁定版本见 [Cargo.lock](../Cargo.lock)。在发布平台运行以下命令，核对实际依赖、许可表达式及各包附带的 LICENSE 和 NOTICE。

```powershell
cargo +1.100.1-msvc tree --locked -p clearwell-desktop -e normal
cargo +1.100.1-msvc metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc
```

不要公开包含本机绝对路径的原始 metadata 输出。修改上游代码时保留来源、许可与改动范围。公开分发二进制之前，核对所有随包组件的署名和许可，特别是 rawler 对应源码、构建和重新链接材料的提供方式。当前随包文本只覆盖重点组件，完整分发审查仍待完成。
