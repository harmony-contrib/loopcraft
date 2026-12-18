//! Contributor profiles from this application's bundled suite snapshot.
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Snapshot {
    contributors: Vec<Account>,
}

#[derive(Deserialize)]
struct Account {
    login: String,
}

static SNAPSHOT: LazyLock<Result<Snapshot, serde_json::Error>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../contributors/contributors.json")));

pub(crate) fn show(app: &mut crate::LoopcraftApp, ui: &mut egui::Ui) {
    let Ok(snapshot) = &*SNAPSHOT else {
        ui.label("Contributor credits unavailable");
        return;
    };
    let mut open_url = None;
    egui::ScrollArea::vertical().max_height(ui.spacing().interact_size.y * 8.0).show(ui, |ui| {
        for account in &snapshot.contributors {
            let profile = ui.link(format!("@{}", account.login));
            app.register_in(ui, &format!("about.contributor.{}", account.login), profile.rect);
            if profile.clicked() {
                open_url = Some(format!("https://github.com/{}", account.login));
            }
        }
    });
    if let Some(url) = open_url {
        app.open_url(ui.ctx(), &url);
    }
}
