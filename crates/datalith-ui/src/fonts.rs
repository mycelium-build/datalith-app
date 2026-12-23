use std::sync::{Arc, LazyLock};

use gpui_kit::{FontFeatures, Global, SharedString};

/// OpenType features for text in the code role: contextual alternates and
/// standard ligatures off, so `!=`, `->` and `=>` keep one glyph per character.
#[must_use]
pub fn code_font_features() -> FontFeatures {
    static FEATURES: LazyLock<FontFeatures> =
        LazyLock::new(|| FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)])));
    FEATURES.clone()
}

#[derive(Clone)]
pub struct ResolvedFonts {
    pub interface: SharedString,
    pub reading: SharedString,
    pub headings: SharedString,
    pub code: SharedString,
}

impl ResolvedFonts {
    #[must_use]
    pub const fn interface(&self) -> &SharedString {
        &self.interface
    }

    #[must_use]
    pub const fn reading(&self) -> &SharedString {
        &self.reading
    }

    #[must_use]
    pub const fn headings(&self) -> &SharedString {
        &self.headings
    }

    #[must_use]
    pub const fn code(&self) -> &SharedString {
        &self.code
    }
}

impl Global for ResolvedFonts {}
