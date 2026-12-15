#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use decimen_core::{
    Compression, PackedOpticalFile, StreamEncoder, block_length, cycle_length,
    ensure_stream_capacity, pack_file,
};
use decimen_ffmpeg::{FFMPEG_VERSION, RawVideoEncoder, bundled_ffmpeg, verify_ffmpeg};
use decimen_qr::{ErrorLevel, QrStream, RenderedCode, grid_dims, tile_grid};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions, Vec2};

const FRAME_BYTES: &[usize] = &[500, 1000, 1465, 1850, 2331, 2953];
const LIVE_FPS: &[usize] = &[10, 15, 20, 30, 55, 60];
const EXPORT_FPS: &[usize] = &[5, 10, 15, 30, 60];
const LIVE_RASTER_SCALE: usize = 8;

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "noto_sans_sc".to_owned(),
        egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/NotoSansSC-Regular.ttf"
        ))
        .into(),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "noto_sans_sc".to_owned());
    }
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Live,
    Video,
}

struct Settings {
    delivery: Delivery,
    frame_bytes: usize,
    live_fps: usize,
    export_fps: usize,
    export_scale: usize,
    grid_codes: usize,
    display_size: usize,
    cycles: usize,
    level: ErrorLevel,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            delivery: Delivery::Live,
            frame_bytes: 2953,
            live_fps: 30,
            export_fps: 10,
            export_scale: 4,
            grid_codes: 1,
            display_size: 900,
            cycles: 2,
            level: ErrorLevel::Low,
        }
    }
}

struct Selected {
    name: String,
    original_size: usize,
    compression: Compression,
    transmitted_size: usize,
    payload: Vec<u8>,
}

struct LiveSession {
    frames: Receiver<Result<RenderedCode, String>>,
    cancel: Arc<AtomicBool>,
    texture: Option<TextureHandle>,
    next_switch: Instant,
    shown_updates: u64,
    cells: Vec<Option<RenderedCode>>,
    cols: usize,
    rows: usize,
    cell_cursor: usize,
    modules: usize,
    version: u8,
}

enum VideoEvent {
    Progress { done: usize, total: usize },
    Finished(PathBuf),
    Failed(String),
    Cancelled,
}

struct VideoJob {
    events: Receiver<VideoEvent>,
    cancel: Arc<AtomicBool>,
}

struct SenderApp {
    settings: Settings,
    selected: Option<Selected>,
    status: String,
    ffmpeg: Result<PathBuf, String>,
    live: Option<LiveSession>,
    video: Option<VideoJob>,
    video_progress: Option<(usize, usize)>,
    video_output: Option<PathBuf>,
}

impl SenderApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let ffmpeg = match bundled_ffmpeg().and_then(|path| {
            let version = verify_ffmpeg(&path)?;
            let _ = version;
            Ok(path)
        }) {
            Ok(path) => Ok(path),
            Err(error) => Err(error.to_string()),
        };
        Self {
            settings: Settings::default(),
            selected: None,
            status: "选择一个文件开始".to_owned(),
            ffmpeg,
            live: None,
            video: None,
            video_progress: None,
            video_output: None,
        }
    }

    fn stop_sessions(&mut self) {
        if let Some(session) = self.live.take() {
            session.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(job) = self.video.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.video_progress = None;
    }

    fn choose_file(&mut self) {
        let Some(path) = rfd::FileDialog::new().pick_file() else {
            return;
        };
        self.stop_sessions();
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("transfer.bin")
            .to_owned();
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.status = format!("读取文件失败：{error}");
                return;
            }
        };
        let media_type = media_type_for(&path);
        match pack_file(&name, media_type, &bytes) {
            Ok(PackedOpticalFile {
                container,
                compression,
                original_size,
                transmitted_size,
            }) => {
                self.selected = Some(Selected {
                    name,
                    original_size,
                    compression,
                    transmitted_size,
                    payload: container,
                });
                self.status = "文件已准备好".to_owned();
            }
            Err(error) => self.status = format!("无法准备文件：{error}"),
        }
    }

    fn start_live(&mut self) {
        let Some(payload_len) = self
            .selected
            .as_ref()
            .map(|selected| selected.payload.len())
        else {
            return;
        };
        if let Err(error) = ensure_stream_capacity(payload_len, self.settings.frame_bytes) {
            self.status = error;
            return;
        }
        self.stop_sessions();
        let selected = self.selected.as_ref().expect("selected checked above");
        let encoder = StreamEncoder::from_frame_bytes(
            &selected.payload,
            self.settings.frame_bytes,
            new_session_id(),
        );
        let k = encoder.k;
        let mut stream = QrStream::new(encoder, self.settings.level);
        let grid = self.settings.grid_codes;
        let (cols, rows) = grid_dims(grid).expect("offered grid size is valid");
        let (tx, rx) = mpsc::sync_channel(grid + 4);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let mut seq = 0u32;
            while !worker_cancel.load(Ordering::Relaxed) {
                let rendered = stream.rasterize(seq, LIVE_RASTER_SCALE);
                let failed = rendered.is_err();
                if tx.send(rendered).is_err() || failed {
                    break;
                }
                seq = seq.wrapping_add(1);
            }
        });
        self.live = Some(LiveSession {
            frames: rx,
            cancel,
            texture: None,
            next_switch: Instant::now(),
            shown_updates: 0,
            cells: std::iter::repeat_with(|| None).take(grid).collect(),
            cols,
            rows,
            cell_cursor: 0,
            modules: 0,
            version: 0,
        });
        self.status = format!("实时发送中 · K = {k} 个源数据块 · {grid} 码布局");
    }

    fn choose_video_output(&mut self) {
        let Some(selected) = &self.selected else {
            return;
        };
        let name = Path::new(&selected.name)
            .with_extension("decimen.mp4")
            .to_string_lossy()
            .into_owned();
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("MP4 video", &["mp4"])
            .set_file_name(name)
            .save_file()
        {
            self.video_output = Some(path);
        }
    }

    fn start_video(&mut self) {
        let Some((payload_len, file_name)) = self
            .selected
            .as_ref()
            .map(|selected| (selected.payload.len(), selected.name.clone()))
        else {
            return;
        };
        let Ok(ffmpeg) = self.ffmpeg.clone() else {
            self.status = "内置 FFmpeg 不可用，请先运行 xtask fetch-ffmpeg".to_owned();
            return;
        };
        let output = self.video_output.clone().or_else(|| {
            rfd::FileDialog::new()
                .add_filter("MP4 video", &["mp4"])
                .set_file_name(
                    Path::new(&file_name)
                        .with_extension("decimen.mp4")
                        .to_string_lossy(),
                )
                .save_file()
        });
        let Some(output) = output else {
            return;
        };
        if let Err(error) = ensure_stream_capacity(payload_len, self.settings.frame_bytes) {
            self.status = error;
            return;
        }
        self.stop_sessions();
        let selected = self.selected.as_ref().expect("selected checked above");
        let encoder = StreamEncoder::from_frame_bytes(
            &selected.payload,
            self.settings.frame_bytes,
            new_session_id(),
        );
        let qr_frames = cycle_length(encoder.k) * self.settings.cycles;
        let grid = self.settings.grid_codes;
        let total = qr_frames.div_ceil(grid);
        let mut stream = QrStream::new(encoder, self.settings.level);
        let scale = self.settings.export_scale;
        let fps = self.settings.export_fps;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let worker_output = output.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<PathBuf, String> {
                let render_grid = |stream: &mut QrStream, first_seq: usize| {
                    let cells: Vec<_> = (0..grid)
                        .map(|offset| stream.rasterize((first_seq + offset) as u32, scale))
                        .collect::<Result<_, _>>()?;
                    tile_grid(&cells)
                };
                let first = render_grid(&mut stream, 0)?;
                let width = first.width;
                let height = first.height;
                let mut encoder =
                    RawVideoEncoder::spawn(&ffmpeg, &worker_output, width, height, fps)
                        .map_err(|e| format!("{e:#}"))?;
                encoder
                    .write_frame(&first.rgba)
                    .map_err(|e| format!("{e:#}"))?;
                let _ = tx.send(VideoEvent::Progress { done: 1, total });
                for frame_index in 1..total {
                    if worker_cancel.load(Ordering::Relaxed) {
                        let _ = encoder.cancel();
                        let _ = tx.send(VideoEvent::Cancelled);
                        return Ok(worker_output);
                    }
                    let image = render_grid(&mut stream, frame_index * grid)?;
                    encoder
                        .write_frame(&image.rgba)
                        .map_err(|e| format!("{e:#}"))?;
                    if frame_index == 1 || (frame_index + 1) % 4 == 0 || frame_index + 1 == total {
                        let _ = tx.send(VideoEvent::Progress {
                            done: frame_index + 1,
                            total,
                        });
                    }
                }
                if worker_cancel.load(Ordering::Relaxed) {
                    encoder.cancel().map_err(|e| format!("{e:#}"))?;
                    let _ = tx.send(VideoEvent::Cancelled);
                    return Ok(worker_output);
                }
                let path = encoder.finish().map_err(|e| format!("{e:#}"))?;
                let _ = tx.send(VideoEvent::Finished(path.clone()));
                Ok(path)
            })();
            if let Err(error) = result {
                let _ = tx.send(VideoEvent::Failed(error));
            }
        });
        self.video = Some(VideoJob { events: rx, cancel });
        self.video_output = Some(output);
        self.video_progress = Some((0, total));
        self.status = format!("Rust/FFmpeg 正在离线生成 {total} 帧，不需要实时等待播放");
    }

    fn poll_live(&mut self, ctx: &egui::Context) {
        let interval = Duration::from_secs_f64(1.0 / self.settings.live_fps as f64);
        let sub_interval = interval / self.settings.grid_codes as u32;
        let mut failed = None;
        if let Some(session) = &mut self.live {
            let now = Instant::now();
            if now - session.next_switch > interval {
                session.next_switch = now;
            }
            let mut painted = 0;
            while now >= session.next_switch && painted < session.cells.len() {
                match session.frames.try_recv() {
                    Ok(Ok(frame)) => {
                        session.modules = frame.modules;
                        session.version = frame.version;
                        session.cells[session.cell_cursor] = Some(frame);
                        session.cell_cursor = (session.cell_cursor + 1) % session.cells.len();
                        session.next_switch += sub_interval;
                        painted += 1;
                    }
                    Ok(Err(error)) => {
                        failed = Some(error);
                        break;
                    }
                    Err(TryRecvError::Empty) => {
                        // No complete code is available yet. Hold the current
                        // grid and discard scheduling debt rather than
                        // replaying stale codes in a burst.
                        session.next_switch = now + sub_interval;
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        failed = Some("二维码生成线程已结束".to_owned());
                        break;
                    }
                }
            }
            if painted > 0 {
                let Some(first) = session.cells.iter().flatten().next() else {
                    return;
                };
                let cell_width = first.width;
                let cell_height = first.height;
                let width = cell_width * session.cols;
                let height = cell_height * session.rows;

                // Keep every other cell intact while one grid position flips,
                // matching the original staggered live sender.
                let mut rgba = vec![255u8; width * height * 4];
                for (index, cell) in session.cells.iter().enumerate() {
                    let Some(cell) = cell else {
                        continue;
                    };
                    let ox = index % session.cols * cell_width;
                    let oy = index / session.cols * cell_height;
                    for y in 0..cell_height {
                        let src = y * cell_width * 4;
                        let dst = ((oy + y) * width + ox) * 4;
                        rgba[dst..dst + cell_width * 4]
                            .copy_from_slice(&cell.rgba[src..src + cell_width * 4]);
                    }
                }
                let image = ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                let texture = session.texture.get_or_insert_with(|| {
                    ctx.load_texture("live-qr", image.clone(), TextureOptions::LINEAR)
                });
                texture.set(image, TextureOptions::LINEAR);
                session.shown_updates += painted as u64;
            }
        }
        if let Some(error) = failed {
            self.live = None;
            self.status = format!("实时发送失败：{error}");
        }
    }

    fn poll_video(&mut self) {
        let mut finished = false;
        let mut cancelled = false;
        let mut messages = Vec::new();
        if let Some(job) = &self.video {
            loop {
                match job.events.try_recv() {
                    Ok(event) => match event {
                        VideoEvent::Progress { done, total } => {
                            self.video_progress = Some((done, total))
                        }
                        VideoEvent::Finished(path) => {
                            self.status = format!("视频已保存：{}", path.display());
                            finished = true;
                        }
                        VideoEvent::Failed(error) => messages.push(error),
                        VideoEvent::Cancelled => {
                            self.status = "已取消视频生成".to_owned();
                            cancelled = true;
                        }
                    },
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if !finished
                            && !cancelled
                            && self.video_progress.map(|v| v.0) != self.video_progress.map(|v| v.1)
                        {
                            messages.push("FFmpeg 编码线程意外结束".to_owned());
                        }
                        break;
                    }
                }
            }
        }
        if let Some(error) = messages.first() {
            self.status = format!("视频生成失败：{error}");
            finished = true;
        }
        if finished || cancelled {
            self.video = None;
        }
    }

    fn ui_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.settings.delivery, Delivery::Live, "实时二维码");
            ui.selectable_value(&mut self.settings.delivery, Delivery::Video, "离线生成 MP4");
        });
        ui.separator();
        ui.label("协议参数");
        egui::ComboBox::from_label("每帧字节数")
            .selected_text(self.settings.frame_bytes.to_string())
            .show_ui(ui, |ui| {
                for value in FRAME_BYTES {
                    ui.selectable_value(&mut self.settings.frame_bytes, *value, value.to_string());
                }
            });
        ui.horizontal(|ui| {
            ui.label("纠错级别");
            ui.selectable_value(&mut self.settings.level, ErrorLevel::Low, "L");
            ui.selectable_value(&mut self.settings.level, ErrorLevel::Medium, "M");
            ui.selectable_value(&mut self.settings.level, ErrorLevel::Quartile, "Q");
            ui.selectable_value(&mut self.settings.level, ErrorLevel::High, "H");
        });
        egui::ComboBox::from_label("二维码布局")
            .selected_text(match self.settings.grid_codes {
                2 => "2 个二维码（1×2）",
                4 => "4 个二维码（2×2）",
                6 => "6 个二维码（2×3）",
                _ => "1 个二维码",
            })
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (1, "1 个二维码"),
                    (2, "2 个二维码（1×2）"),
                    (4, "4 个二维码（2×2）"),
                    (6, "6 个二维码（2×3）"),
                ] {
                    ui.selectable_value(&mut self.settings.grid_codes, value, label);
                }
            });
        match self.settings.delivery {
            Delivery::Live => {
                egui::ComboBox::from_label("每个二维码的目标刷新率")
                    .selected_text(format!("{} fps", self.settings.live_fps))
                    .show_ui(ui, |ui| {
                        for value in LIVE_FPS {
                            ui.selectable_value(
                                &mut self.settings.live_fps,
                                *value,
                                format!("{value} fps"),
                            );
                        }
                    });
                ui.add(
                    egui::Slider::new(&mut self.settings.display_size, 300..=1200)
                        .step_by(50.0)
                        .text("显示大小"),
                );
                ui.small("实时模式按界面尺寸缩放；像素/模块只用于导出文件。");
            }
            Delivery::Video => {
                ui.add(
                    egui::Slider::new(&mut self.settings.export_scale, 2..=8)
                        .step_by(2.0)
                        .text("视频像素/模块"),
                );
                egui::ComboBox::from_label("视频帧率")
                    .selected_text(format!("{} fps", self.settings.export_fps))
                    .show_ui(ui, |ui| {
                        for value in EXPORT_FPS {
                            ui.selectable_value(
                                &mut self.settings.export_fps,
                                *value,
                                format!("{value} fps"),
                            );
                        }
                    });
                ui.add(egui::Slider::new(&mut self.settings.cycles, 1..=5).text("完整循环次数"));
            }
        }
        if let Some(selected) = &self.selected {
            let k = selected
                .payload
                .len()
                .div_ceil(block_length(self.settings.frame_bytes));
            let qr_frames = if self.settings.delivery == Delivery::Video {
                cycle_length(k) * self.settings.cycles
            } else {
                cycle_length(k)
            };
            let frames = if self.settings.delivery == Delivery::Video {
                qr_frames.div_ceil(self.settings.grid_codes)
            } else {
                qr_frames
            };
            ui.separator();
            ui.label(format!("源数据块 K = {k}"));
            ui.label(format!(
                "{}：{} 帧 · {:.1} 秒",
                if self.settings.delivery == Delivery::Video {
                    "视频"
                } else {
                    "一轮"
                },
                frames,
                frames as f64
                    / if self.settings.delivery == Delivery::Video {
                        self.settings.export_fps as f64
                    } else {
                        (self.settings.live_fps * self.settings.grid_codes) as f64
                    }
            ));
        }
    }

    fn ui_live(&mut self, ui: &mut egui::Ui) {
        let Some(session) = &self.live else {
            return;
        };
        let Some(texture) = &session.texture else {
            ui.spinner();
            ui.label("正在生成第一张二维码…");
            return;
        };
        let max = ui.available_size() - Vec2::new(16.0, 16.0);
        let texture_size = texture.size_vec2();
        let display_limit = self.settings.display_size as f32;
        let ratio = (max.x / texture_size.x)
            .min(max.y / texture_size.y)
            .min(display_limit / texture_size.x)
            .min(display_limit / texture_size.y)
            .max(0.1);
        let size = texture_size * ratio;
        ui.centered_and_justified(|ui| {
            ui.add(egui::Image::new((texture.id(), size)));
        });
        ui.label(format!(
            "V{} · {} 模块 · {} 码布局 · 已刷新 {} 个码面",
            session.version,
            session.modules,
            session.cells.len(),
            session.shown_updates
        ));
    }
}

impl eframe::App for SenderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_live(ctx);
        self.poll_video();
        if self.live.is_some() {
            ctx.request_repaint_after(Duration::from_millis(8));
        }
        if self.video.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        egui::SidePanel::left("controls")
            .resizable(true)
            .default_width(310.0)
            .show(ctx, |ui| {
                ui.heading("Decimen 原生发送端");
                ui.label("兼容原版 decimen-optical-transfer 接收端 · 协议 v3");
                ui.add_space(8.0);
                if ui.button("选择文件…").clicked() {
                    self.choose_file();
                }
                if let Some(selected) = &self.selected {
                    ui.label(format!(
                        "{} · {:.1} KB",
                        selected.name,
                        selected.original_size as f64 / 1024.0
                    ));
                    if selected.compression == Compression::Gzip {
                        ui.small(format!(
                            "gzip 后 {:.1} KB",
                            selected.transmitted_size as f64 / 1024.0
                        ));
                    }
                }
                ui.separator();
                let running = self.live.is_some() || self.video.is_some();
                ui.add_enabled_ui(!running, |ui| self.ui_settings(ui));
                ui.separator();
                match self.settings.delivery {
                    Delivery::Live => {
                        if self.live.is_some() {
                            if ui.button("停止").clicked() {
                                self.stop_sessions();
                                self.status = "已停止".to_owned();
                            }
                        } else if ui
                            .add_enabled(self.selected.is_some(), egui::Button::new("开始实时发送"))
                            .clicked()
                        {
                            self.start_live();
                        }
                    }
                    Delivery::Video => {
                        if self.video.is_some() {
                            if ui.button("取消生成").clicked() {
                                self.stop_sessions();
                                self.status = "正在取消…".to_owned();
                            }
                        } else {
                            if ui
                                .add_enabled(
                                    self.selected.is_some(),
                                    egui::Button::new("选择保存位置…"),
                                )
                                .clicked()
                            {
                                self.choose_video_output();
                            }
                            if let Some(output) = &self.video_output {
                                ui.small(output.display().to_string());
                            }
                            if ui
                                .add_enabled(
                                    self.selected.is_some() && self.ffmpeg.is_ok(),
                                    egui::Button::new("生成 MP4"),
                                )
                                .clicked()
                            {
                                self.start_video();
                            }
                        }
                    }
                }
                if let Some((done, total)) = self.video_progress {
                    ui.add(
                        egui::ProgressBar::new(done as f32 / total.max(1) as f32).show_percentage(),
                    );
                    ui.small(format!("{done} / {total} 帧"));
                }
                ui.separator();
                ui.label(&self.status);
                ui.add_space(8.0);
                match &self.ffmpeg {
                    Ok(path) => {
                        ui.small(format!("内置 FFmpeg {FFMPEG_VERSION}"));
                        ui.small(path.display().to_string());
                    }
                    Err(error) => {
                        ui.colored_label(Color32::LIGHT_RED, "固定版本 FFmpeg 尚未准备");
                        ui.small(error);
                    }
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| match self.settings.delivery {
            Delivery::Live => self.ui_live(ui),
            Delivery::Video => {
                ui.vertical_centered(|ui| {
                    ui.heading("离线视频生成");
                    ui.add_space(24.0);
                    ui.label("二维码帧直接送入内置固定版本 FFmpeg。");
                    ui.label("编码不按观看时长等待，也不需要外部 FFmpeg。");
                    ui.add_space(16.0);
                    ui.label("输出将包含所选循环次数，可用播放器循环播放。");
                });
            }
        });
    }
}

fn new_session_id() -> u16 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    ((now ^ (now >> 16)) as u16).max(1)
}

fn media_type_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "md" | "csv" | "json" | "log" => "text/plain",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn startup_error(error: &str) {
    let log = std::env::temp_dir().join("decimen-sender-startup-error.log");
    let report = format!("Decimen sender could not start:\n{error}\n");
    let _ = std::fs::write(&log, &report);
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Decimen sender — startup error")
        .set_description(format!(
            "Decimen sender could not start.\n\n{error}\n\nDiagnostic report: {}",
            log.display()
        ))
        .show();
}

fn run() -> eframe::Result<()> {
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        setup.native_adapter_selector = Some(Arc::new(select_wgpu_adapter));
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 620.0])
            .with_title("Decimen Optical Transfer — Native Sender"),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    };
    eframe::run_native(
        "Decimen Optical Transfer — Native Sender",
        options,
        Box::new(|cc| Ok(Box::new(SenderApp::new(cc)))),
    )
}

fn select_wgpu_adapter(
    adapters: &[eframe::wgpu::Adapter],
    surface: Option<&eframe::wgpu::Surface<'_>>,
) -> Result<eframe::wgpu::Adapter, String> {
    use eframe::wgpu::DeviceType;

    adapters
        .iter()
        .filter(|adapter| surface.is_none_or(|surface| adapter.is_surface_supported(surface)))
        .min_by_key(|adapter| match adapter.get_info().device_type {
            DeviceType::DiscreteGpu => 0,
            DeviceType::IntegratedGpu => 1,
            DeviceType::VirtualGpu => 2,
            DeviceType::Cpu => 3, // WARP/DX12 software fallback
            DeviceType::Other => 4,
        })
        .cloned()
        .ok_or_else(|| {
            if adapters.is_empty() {
                "no graphics adapter was enumerated".to_owned()
            } else {
                let found: Vec<_> = adapters
                    .iter()
                    .map(|adapter| {
                        let info = adapter.get_info();
                        format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type)
                    })
                    .collect();
                format!(
                    "no surface-compatible graphics adapter; found: {}",
                    found.join(", ")
                )
            }
        })
}

fn main() {
    if let Err(error) = run() {
        startup_error(&error.to_string());
    }
}
