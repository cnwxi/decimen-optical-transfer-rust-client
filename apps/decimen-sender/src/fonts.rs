use eframe::egui::Context;

pub fn install(ctx: &Context) {
    if !egui_cjk_font::load_cjk_font_for_locale(ctx, "zh-CN") {
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title("Decimen")
            .set_description("Chinese text may be unreadable. Install a Simplified Chinese font (such as Noto Sans CJK SC) and restart.")
            .show();
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    #[test]
    #[ignore = "requires an installed Chinese font"]
    fn both_families_render_chinese() {
        let ctx = egui::Context::default();
        assert!(egui_cjk_font::load_cjk_font_for_locale(&ctx, "zh-CN"));
        let mut output = ctx.run_pass(Default::default(), |ctx| {
            ctx.fonts_mut(|fonts| {
                for id in [
                    egui::FontId::proportional(16.0),
                    egui::FontId::monospace(16.0),
                ] {
                    assert!(fonts.has_glyphs(&id, "实时二维码离线生成选择文件"));
                }
            });
        });
        output.textures_delta.clear();
    }
}
