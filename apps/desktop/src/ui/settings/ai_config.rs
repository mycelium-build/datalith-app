//! Cached access and validated writes to the machine-local `ai.toml` registry.

use gpui_kit::component::WindowExt as _;
use gpui_kit::{Context, SharedString, Window};

use datalith_ai::{Capability, GlobalConfig};

use crate::app::ai;
use crate::ui::DatalithView;
use crate::ui::notifications;

/// The parsed registry cached by file stamp:
/// render paths read this instead of re-parsing `ai.toml` on every frame.
/// Only the stamp (mtime and length) is read per call,
/// the file is parsed again only when the stamp changes.
struct CachedConfig {
    stamp: Option<(std::time::SystemTime, u64)>,
    config: Option<GlobalConfig>,
    error: Option<String>,
    reported: bool,
}

thread_local! {
    static CONFIG_CACHE: std::cell::RefCell<Option<CachedConfig>> =
        const { std::cell::RefCell::new(None) };
}

/// Drop the cached `ai.toml` after a save so same-length edits within one mtime tick are visible.
pub(in crate::ui::settings) fn invalidate_config_cache() {
    CONFIG_CACHE.with(|cache| {
        *cache.borrow_mut() = None;
    });
    crate::app::vectors::invalidate_search_config_cache();
}

/// `(mtime, len)` of `ai.toml`, `None` when the file is absent or unstatable.
fn config_stamp() -> Option<(std::time::SystemTime, u64)> {
    let path = GlobalConfig::file()?;
    let metadata = std::fs::metadata(&path).ok()?;
    let modified = metadata.modified().ok()?;
    Some((modified, metadata.len()))
}

/// The cached registry, refreshing only when `ai.toml` changed on disk.
/// On a load error the registry is `None` and the error is kept for reporting.
fn refresh_config() -> (Option<GlobalConfig>, Option<String>) {
    let stamp = config_stamp();
    CONFIG_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let stale = cache.as_ref().is_none_or(|cached| cached.stamp != stamp);
        if stale {
            let (config, error) = match ai::load_config() {
                Ok(config) => (Some(config), None),
                Err(error) => (None, Some(error.to_string())),
            };
            *cache = Some(CachedConfig {
                stamp,
                config,
                error,
                reported: false,
            });
        }
        cache.as_ref().map_or((None, None), |cached| {
            (cached.config.clone(), cached.error.clone())
        })
    })
}

/// The cached registry for render paths: defaults on a load error, never a save.
/// Errors are surfaced by [`load_config`] on the next edit.
pub(in crate::ui::settings) fn cached_config() -> GlobalConfig {
    refresh_config().0.unwrap_or_default()
}

/// The saved registry for edits, or `None` on a load error:
/// a malformed `ai.toml` is reported through a notification
/// and never replaced by defaults, so a later save cannot wipe the registry.
pub(in crate::ui::settings) fn load_config(
    window: &mut Window,
    cx: &mut Context<DatalithView>,
) -> Option<GlobalConfig> {
    let (config, error) = refresh_config();
    if let Some(error) = error {
        let unreported = CONFIG_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.as_mut().is_some_and(|cached| {
                let unreported = !cached.reported;
                cached.reported = true;
                unreported
            })
        });
        if unreported {
            window.push_notification(
                notifications::ai_config_load_failed(&anyhow::anyhow!("{error}")),
                cx,
            );
        }
        return None;
    }
    config
}

/// [`load_config`] for handlers that only have an `App` context.
pub(in crate::ui::settings) fn load_config_app(cx: &mut gpui_kit::App) -> Option<GlobalConfig> {
    let (config, error) = refresh_config();
    if let Some(error) = error {
        let unreported = CONFIG_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.as_mut().is_some_and(|cached| {
                let unreported = !cached.reported;
                cached.reported = true;
                unreported
            })
        });
        if unreported {
            notifications::push_window_notification(
                cx,
                notifications::ai_config_load_failed(&anyhow::anyhow!("{error}")),
            );
        }
        return None;
    }
    config
}

/// Apply a mutation to `ai.toml` and persist it, reporting rejected edits or save errors.
pub(in crate::ui::settings) fn update_config(
    cx: &mut gpui_kit::App,
    change: impl FnOnce(&mut GlobalConfig) -> anyhow::Result<()>,
) {
    let Some(mut config) = load_config_app(cx) else {
        return;
    };
    if let Err(error) = change(&mut config) {
        notifications::push_window_notification(
            cx,
            notifications::ai_settings_change_rejected(&error.to_string()),
        );
        return;
    }
    if let Err(error) = ai::save_config(&config) {
        notifications::push_window_notification(cx, notifications::ai_config_save_failed(&error));
    } else {
        invalidate_config_cache();
    }
}

/// Dropdown options for every model matching `capability`, prefixed with a blank `"None"` option.
pub(in crate::ui::settings) fn model_options_for(
    capability: Capability,
) -> Vec<(SharedString, SharedString)> {
    let config = cached_config();
    let mut options = vec![("".into(), "None".into())];
    options.extend(
        config
            .models
            .iter()
            .filter(|(_, model)| model.capability == capability)
            .map(|(alias, model)| {
                (
                    alias.clone().into(),
                    format!("{} ({})", alias, model.model_id).into(),
                )
            }),
    );
    options
}

/// Trimmed text, or `None` when empty.
pub(in crate::ui::settings) fn optional_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}
