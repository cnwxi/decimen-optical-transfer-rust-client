# Repository Guidelines

## 项目结构

本仓库使用 Rust 2024 版，要求 Rust 1.95 或更高版本。原生发送端需兼容原版 Decimen 网页接收端。

- `apps/decimen-sender/` 是基于 egui 的桌面应用，`apps/decimen-cli/` 提供命令行 MP4 导出工具。
- `crates/decimen-core/` 负责文件封装、喷泉编码和协议帧处理，`crates/decimen-qr/` 负责二维码生成、布局和栅格化。
- `crates/decimen-ffmpeg/` 管理固定版本的 FFmpeg 并调用它进行视频编码。`xtask/` 负责下载、校验和发行打包。
- `vendor/egui-cjk-font/` 是适配 egui 0.38.1 的系统中文字体依赖。请勿提交 `vendor/ffmpeg/` 中下载的二进制文件或 `target/`、`dist/` 中的构建产物。

## 构建与运行

在仓库根目录执行以下命令。

- `cargo run -p xtask -- fetch-ffmpeg` 下载适用于当前平台的 FFmpeg 并校验 SHA-256。应用运行时无需联网，也不会从系统 `PATH` 查找 FFmpeg。
- `cargo run -p decimen-sender` 启动桌面应用。
- `cargo check --workspace` 检查工作区内的所有包。
- `cargo build --release -p decimen-sender` 构建发行版。随后运行 `cargo run -p xtask -- bundle`，将发送端、FFmpeg、说明文档和许可证打包到 `dist/<target>/`。

## 代码风格与命名

采用 rustfmt 默认格式，使用四个空格缩进。函数和模块使用 `snake_case`，类型使用 `UpperCamelCase`，常量使用 `SCREAMING_SNAKE_CASE`。提交前运行以下检查。

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

## 测试与兼容性

运行 `cargo test -p decimen-core -p decimen-qr`，执行与发布流程相同的兼容性测试。在对应包的 `src/lib.rs` 中使用 Rust 内置的 `#[test]` 添加用例。测试名应描述预期行为，例如 `parsed_frames_use_the_wire_v3_header`。

- 修改协议时，使用原版 TypeScript 发送端生成的测试向量核对输出。
- 修改栅格化逻辑时，使用独立解码器验证二维码能否正常解码。
- 修改视频导出功能时，生成 MP4 并用原版网页接收端扫码，确认能还原文件。

## 提交与拉取请求

沿用仓库历史中的小写前缀，如 `feat:`、`fix:`、`build:` 或 `ci:`。用简短的英文祈使句概括改动，例如 `fix: make Windows startup self-contained`。

拉取请求应说明改动目的，列出已执行的检查和测试平台。如有关联议题，请附上链接。涉及界面变化时，请附上截图。发布时，标签必须由 `v` 加根目录 `Cargo.toml` 中的工作区版本号组成。
