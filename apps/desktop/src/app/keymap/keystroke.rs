use gpui_kit::{InvalidKeystrokeError, Keystroke, Modifiers, OperatingSystem};

pub const fn host_os() -> OperatingSystem {
    std::cfg_select! {
        target_os = "macos" => OperatingSystem::Mac,
        target_os = "windows" => OperatingSystem::Windows,
        target_os = "freebsd" => OperatingSystem::FreeBsd,
        target_os = "ios" => OperatingSystem::Ios,
        target_os = "android" => OperatingSystem::Android,
        _ => OperatingSystem::Linux,
    }
}

/// Parse a (possibly `secondary-` prefixed) keystroke for the host OS.
pub fn parse_keystroke(source: &str) -> Result<Keystroke, InvalidKeystrokeError> {
    Keystroke::parse_with_os(source, host_os())
}

fn is_secondary(modifiers: Modifiers) -> bool {
    if host_os() == OperatingSystem::Mac {
        modifiers.platform
    } else {
        modifiers.control
    }
}

pub fn display_binding(binding: &str) -> String {
    parse_keystroke(binding).map_or_else(
        |_| binding.to_owned(),
        |keystroke| keystroke.display(host_os()).to_string(),
    )
}

/// The display label for an optional binding.
pub fn display_binding_or_unbound(binding: Option<&str>) -> String {
    binding.map_or_else(|| "No shortcut".to_owned(), display_binding)
}

/// Whether `keys` would type a character in a text field: a printable key
/// alone or with Shift, or on macOS with Option but neither Cmd nor Ctrl.
pub(super) fn types_character(keys: &str) -> bool {
    let Ok(keystroke) = parse_keystroke(keys) else {
        return false;
    };
    let modifiers = keystroke.modifiers;
    if modifiers.control || modifiers.platform || modifiers.function {
        return false;
    }
    if modifiers.alt && host_os() != OperatingSystem::Mac {
        return false;
    }
    keystroke.key == "space" || keystroke.key.chars().count() == 1
}

pub(super) fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .is_some_and(|number| number.parse::<u8>().is_ok_and(|number| number > 0))
}

pub(super) fn same_binding(first: &str, second: &str) -> bool {
    matches!(
        (parse_keystroke(first), parse_keystroke(second)),
        (Ok(first), Ok(second)) if first == second
    )
}

pub fn normalize_binding(binding: &str) -> Option<String> {
    let keystroke = parse_keystroke(binding).ok()?;
    if keystroke.key.is_empty() {
        return None;
    }
    if matches!(keystroke.key.as_str(), "escape" | "tab")
        || (keystroke.key == "enter" && !keystroke.modifiers.modified())
    {
        return None;
    }

    Some(serialize_keystroke(&keystroke))
}

fn serialize_keystroke(keystroke: &Keystroke) -> String {
    let modifiers = &keystroke.modifiers;
    let mut parts = Vec::new();
    if is_secondary(*modifiers) {
        parts.push("secondary".to_owned());
    }
    if cfg!(target_os = "macos") {
        if modifiers.control {
            parts.push("ctrl".to_owned());
        }
    } else if modifiers.platform {
        parts.push("super".to_owned());
    }
    if modifiers.alt {
        parts.push("alt".to_owned());
    }
    if modifiers.shift {
        parts.push("shift".to_owned());
    }
    if modifiers.function {
        parts.push("fn".to_owned());
    }
    parts.push(keystroke.key.to_ascii_lowercase());
    parts.join("-")
}

pub fn captured_binding(keystroke: &Keystroke) -> Option<String> {
    if keystroke.key.is_empty() {
        return None;
    }
    normalize_binding(&serialize_keystroke(keystroke))
}
