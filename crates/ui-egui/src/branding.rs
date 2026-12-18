//! Optional identity for applications embedding LoopCraft's UI.

/// Host-owned identity. Contributor credits and upstream licenses continue to describe the engine.
#[derive(Clone, Copy, Debug)]
pub struct Branding {
    pub name: &'static str,
    pub icon_png: &'static [u8],
    pub attribution: &'static str,
}

impl Branding {
    pub(crate) fn icon(&self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let id = egui::Id::unique(("loopcraft-host-icon", self.icon_png.as_ptr(), self.icon_png.len()));
        if let Some(cached) = ctx.data(|data| data.get_temp::<Option<egui::TextureHandle>>(id)) {
            return cached;
        }
        let texture = image::load_from_memory_with_format(self.icon_png, image::ImageFormat::Png).ok().map(|image| {
            let image = image.resize(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8();
            let color = egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw());
            ctx.load_texture("loopcraft-host-icon", color, egui::TextureOptions::LINEAR)
        });
        ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    }

    pub(crate) fn show_icon(&self, ui: &mut egui::Ui, size: f32) {
        if let Some(texture) = self.icon(ui.ctx()) {
            ui.image((texture.id(), egui::vec2(size, size)));
        }
    }
}

impl crate::LoopcraftApp {
    /// Distribution name, independent of project formats and engine command identifiers.
    pub fn display_name(&self) -> &'static str {
        self.services.branding.map_or("LoopCraft", |branding| branding.name)
    }

    /// Window title for an embedding shell, including the project's name and unsaved state.
    pub fn window_title(&self) -> String {
        let doc = if !self.session.project.title.is_empty() {
            self.session.project.title.as_str()
        } else if let Some(path) = self.session.path.as_deref() {
            std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled")
        } else {
            "Untitled"
        };
        format!("{doc}{} — {}", if self.session.dirty { " *" } else { "" }, self.display_name())
    }
}

#[cfg(test)]
mod tests {
    use super::Branding;
    use crate::{LoopcraftApp, Services};
    use loopcraft_engine::Session;

    #[test]
    fn host_identity_updates_display_name_and_window_title() {
        let app = LoopcraftApp::new(Session::default());
        assert_eq!(app.display_name(), "LoopCraft");
        assert_eq!(app.window_title(), "Untitled — LoopCraft");

        let mut app = app.with_services(Services {
            branding: Some(Branding { name: "Beatrune", icon_png: b"invalid PNG", attribution: "Beatrune. Based on LoopCraft; original credits retained." }),
            ..Default::default()
        });
        assert_eq!(app.display_name(), "Beatrune");
        app.exec("options.project", serde_json::json!({"name": "Night Drive"}));
        assert_eq!(app.window_title(), "Night Drive * — Beatrune");

        app.session.view.about = true;
        let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(1280.0, 800.0)).build_eframe(|cc| app.with_context(&cc.egui_ctx));
        harness.run_steps(3);
        use egui_kittest::kittest::Queryable;
        assert!(harness.query_by_label("About Beatrune").is_some());
        assert!(harness.query_by_label("Beatrune. Based on LoopCraft; original credits retained.").is_some());
        assert!(harness.query_by_label("Contributors").is_some());
        assert!(harness.query_by_label("About LoopCraft").is_none());
    }

    #[test]
    fn host_icon_cache_is_independent_and_invalid_png_is_safe() {
        fn png(color: [u8; 4]) -> &'static [u8] {
            let mut out = std::io::Cursor::new(Vec::new());
            assert!(image::RgbaImage::from_pixel(2, 2, image::Rgba(color)).write_to(&mut out, image::ImageFormat::Png).is_ok());
            Box::leak(out.into_inner().into_boxed_slice())
        }
        let ctx = egui::Context::default();
        let first = Branding { name: "Host", icon_png: png([0, 128, 255, 255]), attribution: "Credits" };
        let second = Branding { icon_png: png([255, 128, 0, 255]), ..first };
        let first_a = first.icon(&ctx).map(|t| t.id());
        let first_b = first.icon(&ctx).map(|t| t.id());
        let second_id = second.icon(&ctx).map(|t| t.id());
        assert!(first_a.is_some());
        assert_eq!(first_a, first_b);
        assert_ne!(first_a, second_id);
        assert!(Branding { icon_png: b"invalid PNG", ..first }.icon(&ctx).is_none());
    }
}
