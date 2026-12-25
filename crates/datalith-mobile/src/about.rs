//! Package identity is native. Only the core and its source stamp come from Cargo.
/// The mobile package inherits the desktop workspace version.
#[uniffi::export]
#[must_use]
pub fn workspace_version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const MIT: &str = include_str!("../../../LICENSE");
const NOTICES: &str = include_str!(concat!(env!("OUT_DIR"), "/notices.txt"));

#[derive(Debug, uniffi::Record)]
pub struct MobileAbout {
    pub app_version: String,
    pub core_version: String,
    pub revision: Option<String>,
    pub description: String,
    pub copyright: String,
    pub privacy_url: String,
    pub terms_url: String,
    pub docs_url: String,
    pub source_url: String,
}

fn source_url(public: Option<&str>, release: Option<&str>) -> String {
    if let Some(sha) = public.filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return format!("{REPOSITORY}/tree/{sha}");
    }
    release
        .filter(|s| {
            s.starts_with('v')
                && s.len() > 1
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        })
        .map_or_else(
            || REPOSITORY.into(),
            |tag| format!("{REPOSITORY}/releases/tag/{tag}"),
        )
}

#[must_use]
#[uniffi::export]
pub fn mobile_about(app_version: String) -> MobileAbout {
    let public = option_env!("DATALITH_PUBLIC_REVISION");
    MobileAbout {
        app_version,
        core_version: workspace_version(),
        revision: option_env!("DATALITH_MOBILE_REVISION")
            .or(public)
            .map(str::to_owned),
        description: "A fast, local-first knowledge workspace.".into(),
        copyright: MIT
            .lines()
            .find(|line| line.starts_with("Copyright"))
            .unwrap_or_default()
            .into(),
        privacy_url: "https://datalith.work/privacy/".into(),
        terms_url: "https://datalith.work/terms/".into(),
        docs_url: "https://datalith.work/docs/".into(),
        source_url: source_url(public, option_env!("DATALITH_RELEASE_TAG")),
    }
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum LicenseDocument {
    Mit,
    Overview,
    Notices,
}

#[must_use]
#[uniffi::export]
pub fn license_title(document: LicenseDocument) -> String {
    match document {
        LicenseDocument::Mit => "MIT License",
        LicenseDocument::Overview => "Licensing overview",
        LicenseDocument::Notices => "Third-party notices",
    }
    .into()
}

/// Fetch the long text only when opening a document.
#[must_use]
#[uniffi::export]
pub fn license_text(document: LicenseDocument) -> String {
    match document {
        LicenseDocument::Mit => MIT.into(),
        LicenseDocument::Overview => include_str!("../../../LICENSING.md").into(),
        LicenseDocument::Notices => {
            let platform = if cfg!(target_os = "android") {
                include_str!("../notices/android.txt")
            } else {
                include_str!("../notices/ios.txt")
            };
            format!("{platform}\n\n{NOTICES}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_and_core_versions_are_distinct() {
        let about = mobile_about("0.1-preview".into());
        assert_eq!(workspace_version(), about.core_version);
        assert_eq!(about.app_version, "0.1-preview");
        assert_eq!(about.core_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(about.copyright, "Copyright (c) 2026 mycelium-build");
        let sha = "d734953dc4eeeae9ec53c7b35f4b79ee6d4ccd27";
        assert_eq!(
            source_url(Some(sha), Some("v1.1.2")),
            format!("{REPOSITORY}/tree/{sha}")
        );
        assert_eq!(
            source_url(None, Some("v1.1.2")),
            format!("{REPOSITORY}/releases/tag/v1.1.2")
        );
        assert_eq!(source_url(None, None), REPOSITORY);
    }

    #[test]
    fn mobile_notices_cover_bundled_assets_and_runtime_libraries() {
        for needle in [
            "Pixeloid Sans",
            "Literata",
            "JetBrains Mono",
            "IBM Plex Sans",
            "Source Serif 4",
            "SIL OPEN FONT LICENSE",
            "Catppuccin",
            "`uniffi`",
            "`turso_core`",
            "Apache License",
            "Mozilla Public License",
        ] {
            assert!(NOTICES.contains(needle), "{needle}");
        }
        assert!(!NOTICES.contains("`gpui`"));
        let android = include_str!("../notices/android.txt");
        for needle in [
            "net.java.dev.jna:jna:5.19.1",
            "libjnidispatch.so",
            "libffi - Copyright",
            "android_system_properties",
            "androidx.compose.material3",
            "org.jetbrains.kotlin:kotlin-stdlib",
        ] {
            assert!(android.contains(needle), "{needle}");
        }
        assert!(include_str!("../notices/ios.txt").contains("kqueue-sys"));
    }
}
