# 参与 Clearwell

欢迎提交可复现的问题、文档改进、翻译和补丁。项目维护者为 timeroar，日常沟通使用简体中文。安全问题请按 [SECURITY.md](SECURITY.md) 私下报告。

## 提交前

1. 从 `master` 新建短分支，围绕一个问题修改。大范围改动请先说明用户场景、兼容性和验收方法。
2. 按 [README](README.md) 准备 Windows x64 环境。先用临时目录或演示数据复现，再写回归用例。不要在真实软件、用户文件或正式隔离区上试验。
3. 阅读[代码结构](docs/IMPLEMENTATION.md)。UI 负责显示和收集意图，扫描、文件保护和系统操作保留在各自模块。优先复用已有组件和校验函数。

## 代码规范

- Rust 2024，UTF-8 无 BOM。模块和函数用 `snake_case`，类型用 `UpperCamelCase`，常量用 `UPPER_SNAKE_CASE`。注释解释约束和原因。
- I/O、解码和扫描放到后台。对用户输入和系统返回值处理失败分支，提供能定位操作的错误。`unsafe` 代码说明前置条件、所有权与资源释放。
- UI 沿用项目按钮、对话框、主题与字体。新文案进入语言资源，检查简中、繁中、英文及回退。窄窗口、深色主题、长路径和失败状态都要可用。
- 配置变更保留默认值与旧文件读取能力。新增依赖请写明理由，审查许可证并按需同步 `Cargo.lock`、第三方声明和打包内容。
- 不提交凭据、私有路径、调试输出或真实用户截图。避免无关文件整篇重排。

## 验证

```powershell
cargo +1.100.1-msvc fmt -p clearwell-desktop -p clearwell-software --check
cargo +1.100.1-msvc check --workspace --all-targets --locked
cargo +1.100.1-msvc test --workspace --locked
git diff --check
```

修改窗口或交互时，在有桌面会话的 Windows 环境运行以下命令。测试脚本会在 `target` 下复制调试程序，使用隔离配置和演示样本。保留测试结果即可，日志和截图先脱敏。

```powershell
cargo +1.100.1-msvc build --locked -p clearwell-desktop
.\scripts\test-desktop.ps1 -MenuInput
```

默认跳过项包含外部媒体工具、真实回收站和特定系统环境用例。先查看单个测试的前置条件，切勿在日常使用的机器上批量执行 `--ignored`。涉及安装器、管理员权限、真实卸载的测试使用可还原虚拟机。

## 提交补丁

提交标题示例为 `fix(scan): 停止扫描后标记不完整结果`。PR 说明复现步骤、用户可见变化、测试命令与结果、未覆盖项和数据风险。界面修改附脱敏截图。提交者保留真实署名，贡献的自有代码按项目 MIT 许可提供。引入第三方内容时保留原作者、来源与许可。
