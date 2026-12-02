//! The strangler bridge's hand-over (architecture §9.1), the only file besides the crate root's
//! re-exports where a legacy feature gates code. Deleted in X1.
//!
//! The screens not moved yet get the old namespace's `Vault` over the session the core opened,
//! through `App::legacy_ios_vault` or `App::legacy_android_vault`: one catalog per vault, never a
//! second. A session builds each wrapper once and hands the same one out until it closes.

#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use std::sync::{Arc, OnceLock};

#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use crate::App;
#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use crate::vault::VaultSession;

/// The old namespaces' wrappers of one session's catalog, built on first use.
#[derive(Default)]
pub struct LegacyVaults {
    #[cfg(feature = "legacy-ios")]
    ios: OnceLock<Arc<datalith_native_ios_ffi::Vault>>,
    #[cfg(feature = "legacy-android")]
    android: OnceLock<Arc<datalith_android_ffi::Vault>>,
}

#[cfg(feature = "legacy-ios")]
impl VaultSession {
    /// The old iOS namespace's `Vault` over this session's catalog.
    pub fn legacy_ios(&self) -> Arc<datalith_native_ios_ffi::Vault> {
        Arc::clone(
            self.legacy().ios.get_or_init(|| {
                datalith_native_ios_ffi::Vault::from_catalog(self.catalog().clone())
            }),
        )
    }
}

#[cfg(feature = "legacy-android")]
impl VaultSession {
    /// The old Android namespace's `Vault` over this session's catalog. The session keeps the
    /// provider mount alive as long as the catalog.
    pub fn legacy_android(&self) -> Arc<datalith_android_ffi::Vault> {
        Arc::clone(
            self.legacy()
                .android
                .get_or_init(|| datalith_android_ffi::Vault::from_catalog(self.catalog().clone())),
        )
    }
}

#[cfg(feature = "legacy-ios")]
#[uniffi::export]
impl App {
    /// The old iOS namespace's `Vault` over the catalog of the vault the core opened, for the iOS
    /// screens not moved yet (S1I). `generation` is the `ShellView::vault_session` the shell
    /// rendered: `None` when that session is not the open one any more (another vault replaced
    /// it) or not open yet, so an old screen never acts on another vault.
    #[must_use]
    pub fn legacy_ios_vault(&self, generation: u64) -> Option<Arc<datalith_native_ios_ffi::Vault>> {
        self.session_for(generation)
            .map(|session| session.legacy_ios())
    }
}

#[cfg(feature = "legacy-android")]
#[uniffi::export]
impl App {
    /// The old Android namespace's `Vault` over the catalog of the vault the core opened, for the
    /// Android screens not moved yet (S1A). `generation` is the `ShellView::vault_session` the
    /// shell rendered: `None` when that session is not the open one any more or not open yet.
    #[must_use]
    pub fn legacy_android_vault(
        &self,
        generation: u64,
    ) -> Option<Arc<datalith_android_ffi::Vault>> {
        self.session_for(generation)
            .map(|session| session.legacy_android())
    }
}
