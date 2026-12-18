//! Platform services injected by an embedding host (such as OpenHarmony).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use crate::{Branding, FileDialog};

/// An asynchronous file dialog request for non-blocking hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDialogRequest {
    Open { purpose: String, extensions: Vec<String> },
    Save { purpose: String, default: PathBuf },
    Folder { default: PathBuf },
}

/// The host's answer to a [`FileDialogRequest`]: picked path, `Ok(None)` on cancel, or an error.
pub type FileDialogAnswer = Result<Option<PathBuf>, String>;

impl FileDialogRequest {
    /// Builds a structured host dialog request from a [`FileDialog`] variant, carrying its
    /// purpose tag, accepted extensions, or suggested file name.
    pub fn from_dialog(dialog: FileDialog) -> Self {
        use loopcraft_engine::{CHANNEL_STATE_EXTENSION, MIXER_STATE_EXTENSION, PROJECT_EXTENSION};
        let exts = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect();
        match dialog {
            FileDialog::Open => Self::Open { purpose: "file.open".into(), extensions: exts(&[PROJECT_EXTENSION]) },
            FileDialog::Save => Self::Save { purpose: "file.save".into(), default: PathBuf::from(format!("untitled.{PROJECT_EXTENSION}")) },
            FileDialog::ExportWav => Self::Save { purpose: "file.exportWav".into(), default: PathBuf::from("song.wav") },
            FileDialog::ExportFlac => Self::Save { purpose: "file.exportFlac".into(), default: PathBuf::from("song.flac") },
            FileDialog::ExportMp3 => Self::Save { purpose: "file.exportMp3".into(), default: PathBuf::from("song.mp3") },
            FileDialog::ExportOgg => Self::Save { purpose: "file.exportOgg".into(), default: PathBuf::from("song.ogg") },
            FileDialog::ExportMidi => Self::Save { purpose: "file.exportMidi".into(), default: PathBuf::from("song.mid") },
            FileDialog::ExportZip => Self::Save { purpose: "file.exportZip".into(), default: PathBuf::from("song.zip") },
            FileDialog::OpenZip => Self::Open { purpose: "file.openZip".into(), extensions: exts(&["zip"]) },
            FileDialog::ImportAudio => {
                let mut extensions = exts(loopcraft_audiofile::EXTENSIONS);
                extensions.push("sf2".into());
                Self::Open { purpose: "file.importAudio".into(), extensions }
            }
            FileDialog::ImportMidi => Self::Open { purpose: "file.importMidi".into(), extensions: exts(&["mid", "midi"]) },
            FileDialog::OpenSoundFont => Self::Open { purpose: "file.openSoundFont".into(), extensions: exts(&["sf2"]) },
            FileDialog::SaveMixerState => Self::Save { purpose: "mixer.saveState".into(), default: PathBuf::from(format!("track.{MIXER_STATE_EXTENSION}")) },
            FileDialog::OpenMixerState => Self::Open { purpose: "mixer.loadState".into(), extensions: exts(&[MIXER_STATE_EXTENSION]) },
            FileDialog::SaveChannelState => {
                Self::Save { purpose: "channel.saveState".into(), default: PathBuf::from(format!("channel.{CHANNEL_STATE_EXTENSION}")) }
            }
            FileDialog::OpenChannelState => Self::Open { purpose: "channel.loadState".into(), extensions: exts(&[CHANNEL_STATE_EXTENSION]) },
            FileDialog::ExportFolder | FileDialog::PluginFolder => Self::Folder { default: PathBuf::new() },
        }
    }
}

/// Optional platform services injected by an embedding host.
#[derive(Default)]
pub struct Services {
    /// Optional identity of the embedding application; upstream contributor credits are retained.
    pub branding: Option<Branding>,
    /// Non-blocking file picker. When set, it takes precedence over the synchronous `FilePicker`.
    /// The app polls the receiver each frame without blocking the UI thread.
    pub file_dialog: Option<Box<dyn Fn(FileDialogRequest) -> Receiver<FileDialogAnswer>>>,
    /// Optional URL opener override. When absent, links are forwarded via `egui::Context::open_url`
    /// (which OpenHarmony's `egui-winit` routes to `OpenHarmonyApp::open_url`).
    pub open_url: Option<Box<dyn Fn(&str) -> Result<(), String>>>,
    /// Optional handler to reveal or open a local file/folder externally. When absent on
    /// OpenHarmony or wasm32, "Show in file manager" controls are hidden.
    pub reveal_file: Option<Box<dyn Fn(&Path) -> Result<(), String>>>,
    /// Optional clipboard text writer override. When absent, copies go through `egui::Context::copy_text`.
    pub copy_text: Option<Box<dyn Fn(&str) -> Result<(), String>>>,
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::mpsc;

    use loopcraft_engine::Session;
    use serde_json::json;

    use super::{FileDialogAnswer, FileDialogRequest, Services};
    use crate::{Branding, FileDialog, LoopcraftApp};

    #[test]
    fn file_dialog_requests_map_every_dialog_variant() {
        assert_eq!(
            FileDialogRequest::from_dialog(FileDialog::Open),
            FileDialogRequest::Open { purpose: "file.open".into(), extensions: vec!["loopproj".into()] }
        );
        assert_eq!(
            FileDialogRequest::from_dialog(FileDialog::Save),
            FileDialogRequest::Save { purpose: "file.save".into(), default: PathBuf::from("untitled.loopproj") }
        );
        assert_eq!(
            FileDialogRequest::from_dialog(FileDialog::ExportWav),
            FileDialogRequest::Save { purpose: "file.exportWav".into(), default: PathBuf::from("song.wav") }
        );
        assert_eq!(
            FileDialogRequest::from_dialog(FileDialog::OpenSoundFont),
            FileDialogRequest::Open { purpose: "file.openSoundFont".into(), extensions: vec!["sf2".into()] }
        );
        assert_eq!(FileDialogRequest::from_dialog(FileDialog::ExportFolder), FileDialogRequest::Folder { default: PathBuf::new() });
        let import = FileDialogRequest::from_dialog(FileDialog::ImportAudio);
        assert!(matches!(import, FileDialogRequest::Open { .. }));
        if let FileDialogRequest::Open { purpose, extensions } = import {
            assert_eq!(purpose, "file.importAudio");
            assert!(extensions.iter().any(|ext| ext == "wav"));
            assert!(extensions.iter().any(|ext| ext == "sf2"));
        }
    }

    #[test]
    fn async_file_dialog_saves_opens_and_guards_concurrent_requests() {
        let dir = std::env::temp_dir().join(format!("loopcraft-services-async-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());

        let requests = Rc::new(RefCell::new(Vec::<FileDialogRequest>::new()));
        let pending_tx = Rc::new(RefCell::new(None::<mpsc::Sender<FileDialogAnswer>>));
        let req_log = Rc::clone(&requests);
        let tx_slot = Rc::clone(&pending_tx);

        let services = Services {
            branding: Some(Branding { name: "Beatrune", icon_png: b"", attribution: "Based on LoopCraft." }),
            file_dialog: Some(Box::new(move |request| {
                req_log.borrow_mut().push(request);
                let (tx, rx) = mpsc::channel();
                *tx_slot.borrow_mut() = Some(tx);
                rx
            })),
            ..Default::default()
        };

        let mut app = LoopcraftApp::new_with_services(Session::default(), services);
        assert!(app.can_pick_files());
        app.exec("channel.step", json!({"channel": 0, "step": 0}));
        assert!(app.session.dirty);

        // Save As starts a non-blocking dialog without blocking.
        app.invoke("file.saveAs");
        assert_eq!(requests.borrow().len(), 1);
        assert!(matches!(requests.borrow()[0], FileDialogRequest::Save { .. }));

        // Starting another while one is open sets status and does not spawn a second request.
        app.invoke("file.importSample");
        assert_eq!(requests.borrow().len(), 1);
        assert!(app.status.contains("already open"));

        // Polling before answer keeps the dialog pending.
        app.poll_file_dialog();
        assert!(app.session.path.is_none());

        // Delivering the saved path completes the save asynchronously.
        let saved = dir.join("beat.loopproj");
        if let Some(tx) = pending_tx.borrow_mut().take() {
            assert!(tx.send(Ok(Some(saved.clone()))).is_ok());
        }
        app.poll_file_dialog();
        assert_eq!(app.session.path.as_deref(), saved.to_str());
        assert!(!app.session.dirty);
        assert!(saved.is_file());

        // Public open_file opens the saved project cleanly.
        app.exec("file.new", json!({}));
        assert!(app.session.path.is_none());
        app.open_file(&saved);
        assert_eq!(app.session.path.as_deref(), saved.to_str());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn services_hooks_intercept_open_url_reveal_and_copy() {
        let urls = Rc::new(RefCell::new(Vec::<String>::new()));
        let revealed = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
        let copied = Rc::new(RefCell::new(Vec::<String>::new()));

        let u = Rc::clone(&urls);
        let r = Rc::clone(&revealed);
        let c = Rc::clone(&copied);

        let mut app = LoopcraftApp::new_with_services(
            Session::default(),
            Services {
                open_url: Some(Box::new(move |url| {
                    u.borrow_mut().push(url.to_owned());
                    Ok(())
                })),
                reveal_file: Some(Box::new(move |path| {
                    r.borrow_mut().push(path.to_path_buf());
                    Ok(())
                })),
                copy_text: Some(Box::new(move |text| {
                    c.borrow_mut().push(text.to_owned());
                    Ok(())
                })),
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        assert!(app.can_reveal_files());
        app.open_url(&ctx, "https://example.com");
        app.reveal_file("/tmp/demo.wav");
        app.copy_text(&ctx, "hello".into());
        assert_eq!(urls.borrow().as_slice(), ["https://example.com"]);
        assert_eq!(revealed.borrow().as_slice(), [PathBuf::from("/tmp/demo.wav")]);
        assert_eq!(copied.borrow().as_slice(), ["hello"]);
    }
}
