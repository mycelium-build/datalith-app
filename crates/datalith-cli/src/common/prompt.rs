//! Interactive fallbacks: a command stopped at its verb asks for what its flags did not give.
//!
//! On a terminal the missing values are prompted; otherwise (a pipe, an agent) a missing
//! value is an error naming its flag, so scripts never hang on a prompt.

use std::io::{BufRead, IsTerminal};

use anyhow::{Context, Result, bail};

use dialoguer::{Confirm, Input, Password, Select};

/// Whether prompts can reach a person: stdin and stderr are both terminals.
pub fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// `value` when given, otherwise a prompt prefilled with `default`.
///
/// # Errors
///
/// Returns an error naming `flag` when the value is missing and nobody can be asked.
pub fn text(
    value: Option<String>,
    label: &str,
    flag: &str,
    default: Option<&str>,
) -> Result<String> {
    if let Some(value) = value {
        return Ok(value.trim().to_string());
    }
    if !interactive() {
        bail!("{flag} is required when not running in a terminal");
    }
    let mut input = Input::<String>::new().with_prompt(label);
    if let Some(default) = default {
        input = input.default(default.to_string());
    }
    let value = input.interact_text().context("The prompt failed")?;
    Ok(value.trim().to_string())
}

/// `value` when given, otherwise a pick among `options` (value, label), starting on `default`.
///
/// # Errors
///
/// Returns an error naming `flag` when the value is missing and nobody can be asked,
/// or there is nothing to pick from.
pub fn choose<T: Clone>(
    value: Option<T>,
    label: &str,
    flag: &str,
    options: &[(T, String)],
    default: usize,
) -> Result<T> {
    if let Some(value) = value {
        return Ok(value);
    }
    if !interactive() {
        bail!("{flag} is required when not running in a terminal");
    }
    if options.is_empty() {
        bail!("Nothing to choose for {label}");
    }
    let labels: Vec<&str> = options.iter().map(|(_, label)| label.as_str()).collect();
    let index = Select::new()
        .with_prompt(label)
        .items(&labels)
        .default(default.min(options.len().saturating_sub(1)))
        .interact()
        .context("The prompt failed")?;
    options
        .get(index)
        .map(|(value, _)| value.clone())
        .context("The prompt returned no choice")
}

/// A yes or no question; `default` when nobody can be asked.
///
/// # Errors
///
/// Returns an error when the prompt fails.
pub fn confirm(label: &str, default: bool) -> Result<bool> {
    if !interactive() {
        return Ok(default);
    }
    Confirm::new()
        .with_prompt(label)
        .default(default)
        .interact()
        .context("The prompt failed")
}

/// A secret typed without echo on a terminal, or one line read from stdin otherwise.
/// Empty means none.
///
/// # Errors
///
/// Returns an error when the terminal or stdin cannot be read.
pub fn secret(label: &str) -> Result<String> {
    let value = if std::io::stdin().is_terminal() {
        Password::new()
            .with_prompt(label)
            .allow_empty_password(true)
            .interact()
            .context("Failed to read the key from the terminal")?
    } else {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .context("Failed to read the key from stdin")?;
        line
    };
    Ok(value.trim().to_string())
}
