# 代码结构

工作区只维护一个桌面入口。由 `clearwell-desktop` 组装界面、扫描任务和软件管理会话。引擎与 Windows 平台操作不依赖视图。

| 目录 | 职责 | 修改入口 |
| --- | --- | --- |
| [clearwell-desktop](../crates/clearwell-desktop/src/) | GPUI Kit 窗口、命令分派、任务反馈 | `main.rs`、`ui/`、`scan.rs`、`disk.rs`、`software.rs` |
| [dupclean-engine](../crates/dupclean-engine/src/) | 请求、遍历、用量、选择保护、文件操作、导出 | `scan.rs`、`progress.rs`、`tools/`、`mft/`、`actions.rs` |
| [clearwell-software](../crates/clearwell-software/src/) | 持有原始程序清单与选择，向窗口提供展示数据 | `windows.rs` |
| [clearwell-uninstall](../crates/clearwell-uninstall/src/) | 软件清单、卸载、包管理、追踪、隔离和还原 | `lib.rs` 和平台模块，`main.rs` 为独立命令行入口 |
| [czkawka_core](../third_party/czkawka_core/) | 本地维护的上游核心补丁 | 通过根清单 `[patch.crates-io]` 引用 |

## 修改前先确认数据流

1. 界面收集路径、预设和工具选项，构造 `ScanRequest`。`ScanRunner::prepare` 先初始化控制器，再将任务交给后台，避免启动后重置停止信号。
2. 磁盘占用等五个空间工具共用遍历结果。`tools/free_space.rs` 维护共享树及分类结果。扫描中的预览有数量限制，最终列表从完整结果生成。改变范围或过滤条件时应丢弃过期结果。
3. 媒体检查通过 `tools/czkawka_bridge.rs` 转换进度与结果。上游暂停和实时回调含进程级状态，编写并发测试时要隔离。
4. 删除、移动、链接及覆盖前重新核对勾选、参考路径和冲突。软件列表仅用于展示，执行时由会话核对原始对象。逐项还原前重读隔离清单。
5. 通用配置和缓存路径由 `config.rs` 解析。保留 `dupclean` 标识、`dupclean.exe` 文件名和旧配置字段兼容性。版本、作者和许可由根 `Cargo.toml` 提供。
