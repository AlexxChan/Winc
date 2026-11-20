# 仓库贡献指南

## 性能与包体积优先

- 性能与发布包体积是开发的第一性原则。每项需求在设计和实现前，都要优先评估对启动、内存、编辑与滚动响应以及发布包大小的影响。选择方案时优先复用现有能力，审慎引入依赖和资源。
- 如果实现需求不可避免地造成大幅性能退化或增加发布包体积，先向用户说明原因、预计影响和可选方案，取得明确同意后再开始开发。
- 涉及性能敏感路径时，用 `cargo xtask bench` 对比改动前后的启动、内存和滚动指标，并在 PR 中附上结果。涉及包体积时，对比相同平台和构建配置下的发布产物大小。

## 上游同步

本项目是一个会持续同步上游改动的 fork。上游仓库为 [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc)。

在现有模块边界内，优先用新文件承载本项目的定制逻辑。必须修改上游已有文件时，将差异控制在必要的接入点，避免混入无关重构、文件迁移或格式化，便于后续合并上游更新。

## 项目结构

- `crates/winc` 是程序入口，`crates/winc-app` 管理窗口、事件和界面。
- `winc-core` 负责文本基础操作，`winc-editor` 负责编辑器行为，`winc-render` 负责渲染，`winc-backend` 负责本地和远程文件访问。平台专用逻辑沿用已有的平台模块划分。
- 应用图标位于 `crates/winc-app/assets/`，Fluent 文案位于 `crates/winc-i18n/locales/`，开发工具位于 `xtask/`，各平台打包脚本位于 `release/`。
- Codex 仓库级技能放在 `.agents/skills/<技能名>/SKILL.md`。

## 构建与开发命令

在仓库根目录执行。`rust-toolchain.toml` 指定 Rust 工具链及 rustfmt、Clippy 组件。

- `cargo run --release` 构建并启动 Winc。在末尾追加 `-- <路径>` 可打开文件或目录。
- `cargo xtask test` 测试相对 `HEAD` 的改动所涉及的 crate。提交 PR 前运行 `cargo xtask test --all` 测试整个工作区。
- `cargo fmt --all --check` 检查格式，`cargo fmt --all` 应用格式化。
- `cargo clippy --workspace --all-targets -- -D warnings` 运行静态检查，并将警告视为错误。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` 构建工作区文档，并将警告视为错误。

## 代码风格与测试

- Rust 代码使用四个空格缩进。模块和函数使用 `snake_case`，类型使用 `UpperCamelCase`。为公开项编写文档，注释在 100 列内换行。
- 新增界面文案时，同时更新 `en-US` 和 `zh-CN` Fluent 文案。
- 新功能和缺陷修复应补充 Rust `#[test]`。单元测试沿用模块现有的 `tests.rs` 等组织方式，集成测试放在所属 crate 的 `tests/`。测试名描述预期行为，例如 `modes_follow_the_commands`。界面视觉变更使用 `winc-app` 的快照测试。
- CI 在 macOS、Linux 和 Windows 上运行测试，目前无数值覆盖率门槛。

## 提交与拉取请求

- 本 fork 的提交遵循 Conventional Commits，格式为 `type[(scope)]: 摘要`。摘要用中文动词开头，最多 50 字，不加句号。示例为 `feat(tabs): 添加固定页签`。提交上游 PR 时，标题沿用上游的英文 `type: subject` 格式。
- 将改动聚焦在一个主题，并向 `dev` 发起 PR。说明改动及原因，关联相关 issue，列出验证命令和已测试的平台。可见的界面变更附上前后对比截图。首次提交上游 PR 时按提示签署 CLA。
