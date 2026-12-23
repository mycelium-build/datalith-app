//! Provider API keys, stored in the OS keychain.
//!
//! One key per provider: service = the channel's stem (`datalith`, `datalith-preview`,
//! `datalith-dev`), account = the provider's name.
//! Nothing else stores keys.
//! An absent key is the normal case for local services and means the request carries no `Authorization` header.

use anyhow::{Context, Result};

use keyring::Entry;

use datalith_core::channel::Channel;

fn entry(provider: &str) -> Result<Entry> {
    Entry::new(Channel::current().stem(), provider)
        .with_context(|| format!("The OS keychain is unavailable for provider {provider}"))
}

/// The provider's stored key, or `None` when it has none.
///
/// # Errors
///
/// Returns an error when the keychain itself fails, not when the key is absent.
pub fn get(provider: &str) -> Result<Option<String>> {
    match entry(provider)?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(anyhow::Error::new(error))
            .context(format!("Failed to read the key of provider {provider}")),
    }
}

/// Store the provider's key, replacing any previous one.
///
/// # Errors
///
/// Returns an error when the keychain itself fails.
pub fn set(provider: &str, key: &str) -> Result<()> {
    entry(provider)?
        .set_password(key)
        .with_context(|| format!("Failed to store the key of provider {provider}"))
}

/// Remove the provider's stored key; an absent key is fine.
///
/// # Errors
///
/// Returns an error when the keychain itself fails, not when the key is absent.
pub fn delete(provider: &str) -> Result<()> {
    match entry(provider)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(anyhow::Error::new(error))
            .context(format!("Failed to remove the key of provider {provider}")),
    }
}

/// Move a provider's stored key to a new account name, for a rename.
///
/// # Errors
///
/// Returns an error when the keychain itself fails.
pub fn rename(old: &str, new: &str) -> Result<()> {
    if let Some(key) = get(old)? {
        set(new, &key)?;
        delete(old)?;
    }
    Ok(())
}
