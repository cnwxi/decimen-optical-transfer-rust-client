**简体中文** | [English](README.en.md)

# Decimen Optical Transfer — Rust 原生发送端

这是一个只实现发送端的原生桌面应用，兼容原版
`decimen-optical-transfer` 浏览器接收端。应用不依赖 WebView，运行时不需要网络。

当前原生版本已经实现：

- v3 协议帧头和 DCF2 文件容器；
- 与原 TypeScript 发送端一致的 systematic-carousel XOR fountain 码流；
- 固定掩码、byte mode 的 QR 生成和整数倍栅格化；
- 使用 `egui` 的原生桌面界面和实时二维码显示；
- 通过适配 egui 0.38.1 的 egui-cjk-font 0.2 加载系统中文字体；
- 与原版一致的 1、2、4、6 码布局：实时模式错开刷新各个码面，视频模式把整组码写入同一个视频帧；
- 通过固定版本、带 SHA-256 校验的 FFmpeg 离线生成 MP4；
- 用于集成验证和自动化处理的原生命令行工具。

接收端不在本项目范围内。你可以让未经修改的原版 Decimen 网页接收端扫描原生实时窗口，或者扫描 Rust 生成的 MP4。

## 环境要求

- Rust 1.95 或更高版本；
- `eframe` 在当前平台需要的构建工具；
- 系统需有中文字体，如微软雅黑、苹方或 Noto Sans CJK SC。Debian/Ubuntu 可用 `sudo apt install fonts-noto-cjk` 安装，编译时还需 `libfontconfig1-dev libfreetype6-dev`；
- 只有执行 `fetch-ffmpeg` 或构建发行包时需要网络。

应用不会搜索系统 `PATH`，也不会调用外部安装的 FFmpeg。

## 在 macOS 上运行

```bash
cd /Users/xavier/Codes/personal/decimen-optical-transfer-rust-client
cargo run -p xtask -- fetch-ffmpeg
cargo run -p decimen-sender
```

`fetch-ffmpeg` 会识别当前平台，下载固定版本的归档，检查归档的 SHA-256，
将可执行文件解压到 `vendor/ffmpeg/ffmpeg-builds-2/<target>/`，并确认它是没有启用
`--enable-nonfree` 的 FFmpeg。

客户端 CI 直接下载 [ffmpeg-builds-2](https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/tag/ffmpeg-builds-2)
中的精简版 FFmpeg 9.0.3。该版本仅用于将 RGBA 帧编码为 H.264 MP4。
如需重新编译，可手动运行 `Build minimal FFmpeg` 工作流。将经过测试的二进制归档、对应源码、构建脚本和许可证发布到新预发布标签后，更新
`crates/decimen-ffmpeg/src/lib.rs` 中的版本、标签和 SHA-256。

检查已经准备好的内嵌 FFmpeg：

```bash
cargo run -p xtask -- doctor
```

## 不使用 GUI 生成 MP4

```bash
cargo run -p decimen-cli -- video \
  /path/to/input.bin /tmp/input.decimen.mp4 \
  --frame-bytes 2953 --scale 4 --fps 10 --cycles 2 --grid 4 --ecc L
```

原生编码器直接生成完整 QR 帧，将原始 RGBA 像素通过管道送入内嵌 FFmpeg。
它不需要等待视频实际播放那么长时间。

## 实时模式与视频模式

1. 在原生窗口中选择文件。
2. 选择“实时二维码”或“离线生成 MP4”。
3. 设置每帧字节数、QR 纠错级别、二维码布局和帧率。
4. 开始实时显示；或者在视频模式下选择输出位置并生成 MP4。

实时二维码在后台线程中生成，使用有界队列与界面线程解耦。性能不足时，
窗口会保留上一张完整二维码，不会显示生成了一半的画面。

实时模式使用与原版相同的“显示大小”设置，二维码由窗口按可用空间缩放。
“像素/模块”只属于文件导出，用来控制写入视频的模块分辨率。

发行包中的 FFmpeg 与发送端位于同一目录，解压后请将两者放在一起。

## 如何接收文件

### 手机直接扫码

1. 用手机浏览器打开 [Decimen 网页接收端](https://decimen.app/receive/)，点击 **启动摄像头** 并允许访问摄像头。
2. 将手机对准发送端的实时二维码或正在播放的 MP4。让所有二维码完整入镜，保持手机稳定，直到接收完成。

### 电脑通过 OBS 虚拟摄像机接收

如果二维码就在同一台电脑上显示，可以用 OBS Studio 将屏幕画面直接传给网页接收端，无需先录制视频。

1. 在 OBS 中添加窗口捕获或显示器捕获来源，选中发送端或播放器所在的窗口或屏幕。
2. 调整画面，让所有二维码及其白边完整可见，避免捕获接收网页本身。点击 **启动虚拟摄像机**。
3. 打开 [Decimen 网页接收端](https://decimen.app/receive/)，启动摄像头并授权。在接收设置中选择 **OBS Virtual Camera**，确认预览中能看到二维码。
4. 开始实时发送或从头播放 MP4。接收完成后，在 OBS 中停止虚拟摄像机。

## 与原网页版的兼容性

兼容性测试直接使用原 TypeScript 实现产生的数据，而不只是在 Rust 编解码器
之间互测：

- systematic 帧和 repair 帧的 v3 线格式 SHA-256 向量；
- DCF2 容器的逐字节哈希；
- 容器解包后的 SHA-256 校验；
- 使用独立解码器验证 QR 栅格可以解码。

原生检查命令：

```bash
cargo test -p decimen-core -p decimen-qr
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

当前 macOS arm64 本机已经完成：

- 原生 GUI 构建和启动；
- 协议向量、容器及 QR 测试；
- 使用内嵌 FFmpeg 实际生成 MP4；
- 使用完整版 FFmpeg 验证导出的视频帧；
- 发行目录打包和打包后启动。

## 构建发行目录

```bash
cargo build --release -p decimen-sender
cargo run -p xtask -- bundle
```

输出位于 `dist/<target>/`，包含：

- 原生发送端可执行文件；
- 与它同目录的固定版本 FFmpeg；
- README；
- 许可证和第三方声明。

为其他目标平台准备：

```bash
cargo run -p xtask -- fetch-ffmpeg --target x86_64-unknown-linux-gnu
cargo build --release -p decimen-sender --target x86_64-unknown-linux-gnu
cargo run -p xtask -- bundle --target x86_64-unknown-linux-gnu
```

支持的发行目标：

- `aarch64-apple-darwin`
- `x86_64-apple-darwin`
- `x86_64-unknown-linux-gnu`
- `aarch64-unknown-linux-gnu`
- `x86_64-pc-windows-msvc`

FFmpeg 提供以上五个目标的构建。客户端发布工作流构建其中的四个目标，不含 Linux arm64。
在手动运行时勾选 `verify_only` 即可仅构建和测试，跳过标签创建和发布。

## 发布版本

发布标签必须与根目录 `Cargo.toml` 中的 workspace 版本一致。例如版本为
`26.12.15` 时，提交版本号和 `Cargo.lock` 后推送 `v26.12.15` 标签：

```bash
git tag v26.12.15
git push origin v26.12.15
```

标签会触发四个平台的构建，并创建或更新对应的 GitHub Release。也可以在
Actions 中手动运行 `build-and-release-native-senders`：标签留空时，会从所选
提交的 `Cargo.toml` 读取版本并生成标签（例如 `26.12.15` 对应
`v26.12.15`）；标签尚不存在时，构建成功后会在该提交上自动创建标签和
Release。填写已有标签则可以重新构建和替换该版本的发行包；标签已指向其他提交
时会停止发布。普通分支推送不会触发发布；带预发布后缀的标签（例如
`v26.12.15-rc.1`）会创建预发布版本。

## 当前功能边界

- 当前支持文件传输；文本片段构造和系统分享面板尚未实现。
- MP4 使用 H.264 全关键帧模式（`-g 1`、CRF 12），以减少帧间压缩对不断变化的
  QR 模块的影响。因此文件会比普通动态视频大。
- macOS 目前输出可直接运行的目录，尚未签名和封装为 `.app`；Windows 安装器、
  代码签名和 Linux 发行包也需要后续发布工程处理。

分发二进制前，请同时阅读 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

