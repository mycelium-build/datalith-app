//! The one string table (architecture §12.5).
//!
//! Every word the apps show comes from `strings/<language>.toml`, embedded here, and reaches the
//! shells resolved inside the view models: a shell never sees a key and holds no UI string.
//! `TextId` names each key once, so a key the code uses but the table lacks, or a key nobody uses,
//! fails `parity_strings_are_complete`. English is the only language for now, as on the desktop.

use std::collections::BTreeMap;
use std::sync::OnceLock;

macro_rules! texts {
    ($($(#[$doc:meta])* $variant:ident => $key:literal,)+) => {
        /// A static string of the table, named after its key.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum TextId {
            $($(#[$doc])* $variant,)+
        }

        impl TextId {
            /// Every string, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The key in `strings/<language>.toml`.
            #[must_use]
            pub const fn key(self) -> &'static str {
                match self {
                    $(Self::$variant => $key,)+
                }
            }

            /// The variant's name, as the sources spell it (`TextId::<name>`).
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)+
                }
            }
        }
    };
}

texts! {
    CommandSettingsOpen => "command.settings.open",
    SettingsRootTitle => "settings.root.title",
    SettingGroupGeneral => "setting.group.general",
    SettingGeneralOpenMode => "setting.general.open_mode",
    SettingGeneralOpenModeReading => "setting.general.open_mode.reading",
    SettingGeneralOpenModeEditing => "setting.general.open_mode.editing",
}

/// The language every other one falls back to, key by key.
pub const FALLBACK: &str = "en";

/// Every table the core embeds, by language subtag. A file of `strings/` that is not listed here
/// fails `parity_strings_are_complete`.
pub const LOCALES: &[(&str, &str)] = &[(FALLBACK, include_str!("../strings/en.toml"))];

/// One language's table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StringTable {
    /// App strings, by key.
    pub texts: BTreeMap<String, String>,
    /// The `[platform]` names: the app and the share target, which the platform files must hold.
    pub platform_names: BTreeMap<String, String>,
}

/// Reads a table: top-level keys are app strings, `[platform]` holds the platform names, and
/// anything else is refused.
///
/// # Errors
/// The text is not TOML, or holds a value that is not a string.
pub fn parse(source: &str) -> Result<StringTable, String> {
    let table: toml::Table = source
        .parse()
        .map_err(|error: toml::de::Error| error.to_string())?;
    let mut out = StringTable::default();
    for (key, value) in table {
        match value {
            toml::Value::String(text) => {
                out.texts.insert(key, text);
            }
            toml::Value::Table(platform) if key == "platform" => {
                for (name, value) in platform {
                    let toml::Value::String(text) = value else {
                        return Err(format!("platform.{name}: expected a string"));
                    };
                    out.platform_names.insert(name, text);
                }
            }
            other => {
                return Err(format!(
                    "{key}: expected a string, found {}",
                    other.type_str()
                ));
            }
        }
    }
    Ok(out)
}

fn tables() -> &'static [(&'static str, StringTable)] {
    static TABLES: OnceLock<Vec<(&'static str, StringTable)>> = OnceLock::new();
    TABLES.get_or_init(|| {
        LOCALES
            .iter()
            // A table that does not parse resolves to keys; the parity tests refuse it first.
            .map(|(language, source)| (*language, parse(source).unwrap_or_default()))
            .collect()
    })
}

/// The language subtag of a BCP 47 tag, lower-cased: `fr-CA` and `fr_CA` give `fr`.
fn language(locale: &str) -> String {
    locale
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// The text of `id` in the language of `locale`, else in English, else its key.
#[must_use]
pub fn text(id: TextId, locale: &str) -> &'static str {
    let language = language(locale);
    let find = |wanted: &str| {
        tables()
            .iter()
            .find(|(name, _)| *name == wanted)
            .and_then(|(_, table)| table.texts.get(id.key()))
            .map(String::as_str)
    };
    find(&language)
        .or_else(|| find(FALLBACK))
        .unwrap_or_else(|| id.key())
}

#[cfg(test)]
mod tests {
    use super::{TextId, language, parse, text};

    #[test]
    fn locales_fall_back_to_english() {
        assert_eq!(language("fr-CA"), "fr");
        assert_eq!(language("pt_BR"), "pt");
        assert_eq!(text(TextId::CommandSettingsOpen, "en-GB"), "Settings");
        assert_eq!(text(TextId::CommandSettingsOpen, "fr-FR"), "Settings");
        assert_eq!(text(TextId::CommandSettingsOpen, ""), "Settings");
    }

    #[test]
    fn only_strings_are_accepted() {
        assert!(parse("\"a.b\" = \"x\"\n[platform]\napp_name = \"y\"").is_ok());
        assert!(parse("a = 1").is_err());
        assert!(parse("[other]\na = \"x\"").is_err());
        assert!(parse("[platform]\napp_name = 1").is_err());
    }
}
