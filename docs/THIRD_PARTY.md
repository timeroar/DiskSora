# 第三方代码与资源

[仓库 MIT 许可](../LICENSE)适用于 timeroar 的 DiskSora 自有代码。上游代码、素材与外部程序按各自条款使用。

| 来源 | 使用范围与变更 | 声明 |
| --- | --- | --- |
| [Czkawka](https://github.com/qarmin/czkawka) · Rafał Mikrut | `czkawka_core` 12.0.2，本地补丁包含暂停、实时结果、云文件和缓存路径处理。上游修订见 [.cargo_vcs_info.json](../third_party/czkawka_core/.cargo_vcs_info.json) | [MIT](../third_party/czkawka_core/LICENSE_MIT) · [测试素材 CC BY 4.0](../third_party/czkawka_core/LICENSE_CC_BY_4_TEST_FILES) |
| [RID-Uninstaller](https://github.com/Buggo404/RID-Uninstaller) · Buggo404 | 从 0.2.0 的 `a11e5d0` 移植并修改卸载核心与命令行。文件范围和参考模块见移植记录 | [MIT 与移植记录](../crates/disksora-uninstall/NOTICE) |
| GPUI Kit 1.0.0、GPUI 0.3.0 等 | 桌面组件与渲染 | [Apache-2.0](../licenses/GPUI-Apache-2.0.txt) |
| Lucide 与 Feather | GPUI Kit 图标资源 | [图标版权及许可](../licenses/Lucide.txt) |
| [rawler](https://github.com/dnglab/dnglab) 0.7.2 | czkawka_core 引入的 RAW 图像处理依赖 | [LGPL-2.1](../licenses/rawler-LGPL-2.1.txt) |
| FFmpeg、FFprobe | 可选外部进程，用户另行配置或下载 | 以所选构建附带的许可为准，安装包和便携包未捆绑 |

## Windows x64 分发范围

[NOTICE](../NOTICE) 汇总版权归属。[依赖清单](../licenses/Windows-dependencies.txt)列出了桌面端默认功能下的第三方常规依赖、锁定版本、许可表达式和对应源码。范围包括间接依赖和过程宏，不含仅用于开发或构建的依赖，也不代表每个包的所有代码均链接进最终程序。清单中的多重许可沿用上游声明，例如 self_cell 采用 Apache-2.0 选项。

安装版和便携版使用相同的分发材料。打包脚本将上游许可及署名汇总为 `licenses/Third-party.txt`，并把工作区源码、修改过的 czkawka_core、Cargo.toml、Cargo.lock、重新链接说明和下列库的原始源码包放入 `licenses/Sources.zip`。压缩包中的 `sources/*.crate` 可用 tar 解压，SHA-256 对应 [Cargo.lock](../Cargo.lock)。未捆绑的其余依赖由 Cargo 按锁文件下载。

## rawler 与 LGPL-2.1

DiskSora 通过 czkawka_core 链接未修改的 [rawler 0.7.2 源码](https://static.crates.io/crates/rawler/rawler-0.7.2.crate)。该库及其使用受 [LGPL-2.1](../licenses/rawler-LGPL-2.1.txt) 约束。允许用户为自己使用而修改程序，并为调试这些修改进行逆向工程。按[重新链接说明](RELINK.md)将 rawler 切换到本地源码后即可重新生成可执行文件。

## MPL-2.0 组件

以下各包按 [MPL-2.0](../licenses/MPL-2.0.txt) 使用，DiskSora 未修改这些库。点击包名可获得对应版本的源码。

| 包名及源码 | 版本 |
| --- | --- |
| [option-ext](https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate) | 0.2.0 |
| [symphonia](https://static.crates.io/crates/symphonia/symphonia-0.6.1.crate) | 0.6.1 |
| [symphonia-bundle-flac](https://static.crates.io/crates/symphonia-bundle-flac/symphonia-bundle-flac-0.6.1.crate) | 0.6.1 |
| [symphonia-bundle-mp3](https://static.crates.io/crates/symphonia-bundle-mp3/symphonia-bundle-mp3-0.6.1.crate) | 0.6.1 |
| [symphonia-codec-aac](https://static.crates.io/crates/symphonia-codec-aac/symphonia-codec-aac-0.6.1.crate) | 0.6.1 |
| [symphonia-codec-adpcm](https://static.crates.io/crates/symphonia-codec-adpcm/symphonia-codec-adpcm-0.6.1.crate) | 0.6.1 |
| [symphonia-codec-alac](https://static.crates.io/crates/symphonia-codec-alac/symphonia-codec-alac-0.6.1.crate) | 0.6.1 |
| [symphonia-codec-pcm](https://static.crates.io/crates/symphonia-codec-pcm/symphonia-codec-pcm-0.6.1.crate) | 0.6.1 |
| [symphonia-codec-vorbis](https://static.crates.io/crates/symphonia-codec-vorbis/symphonia-codec-vorbis-0.6.1.crate) | 0.6.1 |
| [symphonia-common](https://static.crates.io/crates/symphonia-common/symphonia-common-0.6.1.crate) | 0.6.1 |
| [symphonia-core](https://static.crates.io/crates/symphonia-core/symphonia-core-0.6.1.crate) | 0.6.1 |
| [symphonia-format-caf](https://static.crates.io/crates/symphonia-format-caf/symphonia-format-caf-0.6.1.crate) | 0.6.1 |
| [symphonia-format-isomp4](https://static.crates.io/crates/symphonia-format-isomp4/symphonia-format-isomp4-0.6.1.crate) | 0.6.1 |
| [symphonia-format-mkv](https://static.crates.io/crates/symphonia-format-mkv/symphonia-format-mkv-0.6.1.crate) | 0.6.1 |
| [symphonia-format-ogg](https://static.crates.io/crates/symphonia-format-ogg/symphonia-format-ogg-0.6.1.crate) | 0.6.1 |
| [symphonia-format-riff](https://static.crates.io/crates/symphonia-format-riff/symphonia-format-riff-0.6.1.crate) | 0.6.1 |
| [symphonia-metadata](https://static.crates.io/crates/symphonia-metadata/symphonia-metadata-0.6.1.crate) | 0.6.1 |

## 核查和更新

在 Windows x64 上安装 Python 3.11+、Git 和仓库指定的 Rust 工具链，运行以下命令。

```powershell
python scripts/windows-notices.py --output target/notices-check
```

- CI 和打包使用同一检查。程序读取锁定的 Cargo 依赖树，核对清单、许可证和源码校验值。请勿上传包含本机路径的原始 Cargo metadata。
- 依赖变动时，先核查新增许可、上游署名、资源和源码提供要求，更新上表及重新链接示例，再加 `--update` 刷新清单，并审阅差异。清单检查无法替代对新增代码、素材和许可证兼容性的人工审查。
- 部分 crate 未附许可正文。双许可包可使用 Apache-2.0 选项。alloc-stdlib 与 rust-i18n 子包沿用各自项目的许可，clipboard-win 使用 Boost 1.0，SeaHash 和 rusty-chromaprint 使用其清单声明的 MIT 条款。[Taffy 正文](../scripts/notices/taffy-MIT.txt)来自[该版上游仓库](https://github.com/DioxusLabs/taffy/blob/d0ab9cf7344d702d2d24774d31e5237bde989c14/LICENSE)。
- 发布前按[发布检查表](RELEASE.md)检查两种包并验证重新链接。旧版安装包（包括 v0.1.4）未包含新增的归档。可从[对应标签](https://github.com/timeroar/DiskSora/tags)获取当时的应用源码及锁文件，按版本下载上游源码。便携版内置更新只替换程序，请从相应版本的完整 ZIP 获取配套材料。
