//! The strangler bridge's hand-over (architecture §9.1), the only file besides the crate root's
//! re-exports where a legacy feature gates code. Deleted in X1.
//!
//! The screens not moved yet get the old namespace's `Vault` over the session the core opened,
//! through `App::legacy_ios_vault` or `App::legacy_android_vault`: one catalog per vault, never a
//! second. A session builds each wrapper once and hands the same one out until it closes.

#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use std::sync::{Arc, OnceLock};

#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use crate::App;
#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use crate::update::Event;
#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use crate::vault::VaultSession;
#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
use crate::view::ToastKind;

/// The ids of legacy toasts: far above any id the core counts to, so the two never meet.
#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
static LEGACY_TOASTS: AtomicU64 = AtomicU64::new(1 << 53);

#[cfg(any(feature = "legacy-ios", feature = "legacy-android"))]
#[uniffi::export]
impl App {
    /// Shows a toast for a screen not moved to the core yet, on the core's stack: the core times,
    /// stacks and announces it like its own. Returns its id, so the shell can run `action`'s code
    /// when it dispatches `ToastAction` with it; the core only ends the toast then. Text comes
    /// from the legacy screen, never from a moved one.
    ///
    /// `session` binds an action that acts on a vault (a task's Undo) to the `ShellView::vault_session`
    /// it acts on: the toast ends when that vault goes, and never shows over another one. The
    /// shell checks the session again where its action writes.
    ///
    /// # Errors
    /// The core thread ended.
    pub fn legacy_toast(
        &self,
        kind: ToastKind,
        text: String,
        action: Option<String>,
        session: Option<u64>,
    ) -> Result<u64, crate::CoreError> {
        let id = LEGACY_TOASTS.fetch_add(1, Ordering::Relaxed);
        self.runtime
            .send(Event::LegacyToast {
                id,
                kind,
                text,
                action,
                session,
            })
            .map_err(|reason| crate::CoreError::Stopped { reason })?;
        Ok(id)
    }
}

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
