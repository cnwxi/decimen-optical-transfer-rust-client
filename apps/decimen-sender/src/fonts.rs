use std::path::{Path, PathBuf};

use ab_glyph::{Font, FontRef};
use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};

#[cfg(target_os = "macos")]
fn candidates() -> Vec<(PathBuf, u32)> {
    vec![
        // STHeiti's second face is Simplified Chinese.
        ("/System/Library/Fonts/STHeiti Light.ttc".into(), 1),
        ("/System/Library/Fonts/STHeiti Medium.ttc".into(), 1),
        ("/System/Library/Fonts/PingFang.ttc".into(), 0),
    ]
}

#[cfg(windows)]
fn candidates() -> Vec<(PathBuf, u32)> {
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()))
        .join("Fonts");
    [
        "msyh.ttc",
        "msyh.ttf",
        "simhei.ttf",
        "simsun.ttc",
        "Deng.ttf",
    ]
    .into_iter()
    .map(|name| (dir.join(name), 0))
    .collect()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn candidates() -> Vec<(PathBuf, u32)> {
    let mut paths = Vec::new();
    if let Ok(output) = std::process::Command::new("fc-match")
        .args(["-f", "%{file}\\n%{index}", "sans-serif:lang=zh-cn"])
        .output()
        && output.status.success()
        && let Ok(result) = String::from_utf8(output.stdout)
        && let Some((path, index)) = result.split_once('\n')
        && let Ok(index) = index.parse()
    {
        paths.push((path.into(), index));
    }
    paths.extend([
        (
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".into(),
            2,
        ),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc".into(), 0),
    ]);
    paths
}

fn load(path: &Path, index: u32) -> Option<FontData> {
    let bytes = std::fs::read(path).ok()?;
    let face = FontRef::try_from_slice_and_index(&bytes, index).ok()?;
    if !"中文发送二维码".chars().all(|ch| face.glyph_id(ch).0 != 0) {
        return None;
    }
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    Some(data)
}

pub fn install(ctx: &Context) {
    let Some(data) = candidates()
        .into_iter()
        .find_map(|(path, index)| load(&path, index))
    else {
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title("Decimen")
            .set_description("Chinese text may be unreadable. Install a Simplified Chinese system font and restart.")
            .show();
        return;
    };
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("system-cjk".into(), data.into());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("system-cjk".into());
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn invalid_font_is_skipped() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"invalid font").unwrap();
        assert!(load(file.path(), 0).is_none());
    }

    #[test]
    #[ignore = "requires an installed Chinese font"]
    fn both_families_render_chinese() {
        let ctx = Context::default();
        install(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.fonts(|fonts| {
                for id in [
                    egui::FontId::proportional(16.0),
                    egui::FontId::monospace(16.0),
                ] {
                    assert!(fonts.has_glyphs(&id, "实时二维码离线生成选择文件"));
                }
            });
        });
    }
}
