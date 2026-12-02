//! Export a snapshot so a share target can read a document from any vault,
//! including Documentation and external providers, without access to the vault.
use super::Workspace;
use datalith_vault::source;
use gpui_kit::{AppContext as _, Context};
use std::path::Path;

#[cfg(target_os = "android")]
use crate::android_folder as host;
#[cfg(target_os = "ios")]
use crate::ios as host;

fn snapshot(
    path: &Path,
    editor: Option<&str>,
) -> anyhow::Result<(tempfile::TempDir, std::path::PathBuf)> {
    let name = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Missing file name"))?;
    let cache = host::share_cache()?.join("datalith-share");
    std::fs::create_dir_all(&cache)?;
    // Android receivers can open the URI after the chooser has gone away.
    // Keep each export independent and expire old copies on the next share.
    for entry in std::fs::read_dir(&cache)?.flatten() {
        if entry.file_name().as_encoded_bytes().starts_with(b"share-")
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86_400)
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let dir = tempfile::Builder::new()
        .prefix("share-")
        .tempdir_in(cache)?;
    let file = dir.path().join(name);
    if let Some(text) = editor {
        std::fs::write(&file, text)?;
    } else {
        std::fs::write(&file, source::read(path)?)?;
    }
    Ok((dir, file))
}

impl Workspace {
    pub(super) fn share_document(&self, cx: &Context<Self>) {
        use datalith_core::file_types::FileKind;
        let Some(doc) = self.current() else { return };
        let path = doc.path.clone();
        let image = FileKind::for_path(&path) == Some(FileKind::Image);
        let handler = doc.handler.read(cx);
        if matches!(
            FileKind::for_path(&path),
            Some(FileKind::Base | FileKind::TodoTxt)
        ) || !matches!(
            handler.touch_context(cx),
            datalith_ui::handler::TouchContext::Document
        ) {
            return;
        }
        // A provider save may still be in flight when the user taps Share.
        let editor = handler
            .input()
            .filter(|_| !image && !handler.is_read_only())
            .map(|input| input.read(cx).value());
        cx.spawn(async move |this, cx| {
            let export = cx
                .background_spawn(async move { snapshot(&path, editor.as_deref()) })
                .await;
            let _ = this.update(cx, |s, cx| {
                let result = export.and_then(|(dir, file)| {
                    host::share_file(&file, image)?;
                    // The receiving host owns the lifetime from here.
                    let _ = dir.keep();
                    Ok(())
                });
                if let Err(error) = result {
                    s.message = Some(format!("Could not share the file: {error}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
