/// The words the apps show. They write none of their own (`tests/apps.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum TextKey {
    AppName,
    OpenFolder,
    OpenDocumentation,
}

#[uniffi::export]
#[must_use]
pub fn text(key: TextKey) -> String {
    match key {
        TextKey::AppName => "Datalith",
        TextKey::OpenFolder => "Open a folder",
        TextKey::OpenDocumentation => "Open documentation",
    }
    .to_owned()
}
