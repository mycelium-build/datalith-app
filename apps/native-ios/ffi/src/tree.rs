use std::path::Path;

use datalith_core::file_types::FileKind;
use datalith_vault::path::display_name;

use crate::{VaultError, relative};

#[derive(Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NodeKind {
    Folder,
    Note,
    Todo,
    Base,
    Image,
    Other,
}

#[derive(uniffi::Record)]
pub struct TreeNode {
    pub path: String,
    pub name: String,
    pub kind: NodeKind,
    #[allow(
        clippy::use_self,
        reason = "UniFFI metadata constants require the concrete type"
    )]
    pub children: Vec<TreeNode>,
}

pub fn title(path: &Path) -> String {
    if FileKind::for_path(path) == Some(FileKind::Markdown) {
        return path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
    display_name(path).to_owned()
}

pub fn children(root: &Path, dir: &Path) -> Result<Vec<TreeNode>, VaultError> {
    let mut nodes = Vec::new();
    for entry in dir.read_dir()? {
        let entry = entry?;
        let path = entry.path();
        let ty = entry.file_type()?;
        if display_name(&path).starts_with('.') || !(ty.is_file() || ty.is_dir()) {
            continue;
        }
        let (kind, nested) = if ty.is_dir() {
            (NodeKind::Folder, children(root, &path)?)
        } else {
            let kind = match FileKind::for_path(&path) {
                Some(FileKind::Markdown) => NodeKind::Note,
                Some(FileKind::TodoTxt) => NodeKind::Todo,
                Some(FileKind::Base) => NodeKind::Base,
                Some(FileKind::Image) => NodeKind::Image,
                None => NodeKind::Other,
            };
            (kind, Vec::new())
        };
        nodes.push(TreeNode {
            path: relative(root, &path).ok_or(VaultError::InvalidPath)?,
            name: if ty.is_dir() {
                display_name(&path).to_owned()
            } else {
                title(&path)
            },
            kind,
            children: nested,
        });
    }
    nodes.sort_by_cached_key(|node| {
        (
            node.kind != NodeKind::Folder,
            node.name.to_lowercase(),
            node.path.clone(),
        )
    });
    Ok(nodes)
}
