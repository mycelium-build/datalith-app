//! Release channel identity, stamped at build time from the repository's `CHANNEL` file.
//!
//! Every binary built from one checkout shares it, so the app and the CLI of a channel
//! read and write the same data, apart from the other channels.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channel {
    Stable,
    Preview,
    Dev,
}

impl Channel {
    #[must_use]
    pub fn current() -> Self {
        match include_str!("../../../CHANNEL").trim() {
            "stable" => Self::Stable,
            "preview" => Self::Preview,
            _ => Self::Dev,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Preview => "preview",
            Self::Dev => "dev",
        }
    }

    #[must_use]
    pub const fn product_name(self) -> &'static str {
        match self {
            Self::Stable => "Datalith",
            Self::Preview => "Datalith Preview",
            Self::Dev => "Datalith Dev",
        }
    }

    #[must_use]
    pub const fn identifier(self) -> &'static str {
        match self {
            Self::Stable => "build.mycelium.datalith",
            Self::Preview => "build.mycelium.datalith-preview",
            Self::Dev => "build.mycelium.datalith-dev",
        }
    }

    /// The channel's file-system, keychain, and CLI command name.
    #[must_use]
    pub const fn stem(self) -> &'static str {
        match self {
            Self::Stable => "datalith",
            Self::Preview => "datalith-preview",
            Self::Dev => "datalith-dev",
        }
    }

    /// The channel's desktop application command name.
    #[must_use]
    pub const fn app_executable(self) -> &'static str {
        match self {
            Self::Stable => "datalith-app",
            Self::Preview => "datalith-preview-app",
            Self::Dev => "datalith-dev-app",
        }
    }

    /// The directory a channel keeps in the vault's `.datalith` folder, none for Stable.
    #[must_use]
    pub fn vault_directory(self) -> Option<&'static str> {
        (self != Self::Stable).then(|| self.name())
    }

    #[must_use]
    pub const fn update_endpoint(self) -> Option<&'static str> {
        match self {
            Self::Stable => Some("https://updates.datalith.work/stable"),
            Self::Preview => Some("https://updates.datalith.work/preview"),
            Self::Dev => None,
        }
    }
}
