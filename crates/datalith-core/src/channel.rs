//! Release channel identity, stamped at build time from the repository's `CHANNEL` file.
//!
//! Every binary built from one checkout shares it, so the app and the CLI of a channel
//! read and write the same data, apart from the other channels.

/// A Datalith release channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channel {
    /// The production release channel.
    Stable,
    /// The pre-release preview channel.
    Preview,
    /// The local development channel.
    Dev,
}

impl Channel {
    /// The release channel baked into this binary at build time.
    #[must_use]
    pub const fn current() -> Self {
        const CURRENT: Channel = Channel::parse(include_str!("../../../CHANNEL"));
        CURRENT
    }

    // Evaluated at compile time for the baked-in `CHANNEL` file so a typo fails the build rather than silently shipping a Dev binary.
    #[allow(clippy::panic)]
    const fn parse(raw: &str) -> Self {
        match raw.trim_ascii().as_bytes() {
            b"stable" => Self::Stable,
            b"preview" => Self::Preview,
            b"dev" => Self::Dev,
            _ => panic!("unknown release channel in CHANNEL, expected stable, preview, or dev"),
        }
    }

    /// The lowercase channel slug (`stable`, `preview`, or `dev`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Preview => "preview",
            Self::Dev => "dev",
        }
    }

    /// The user-facing application name for this channel.
    #[must_use]
    pub const fn product_name(self) -> &'static str {
        match self {
            Self::Stable => "Datalith",
            Self::Preview => "Datalith Preview",
            Self::Dev => "Datalith Dev",
        }
    }

    /// The reverse-DNS bundle / application identifier for this channel.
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
    pub const fn vault_directory(self) -> Option<&'static str> {
        match self {
            Self::Stable => None,
            Self::Preview | Self::Dev => Some(self.name()),
        }
    }

    /// The auto-updater endpoint URL for this channel, or `None` for Dev builds.
    #[must_use]
    pub const fn update_endpoint(self) -> Option<&'static str> {
        match self {
            Self::Stable => Some("https://updates.datalith.work/stable"),
            Self::Preview => Some("https://updates.datalith.work/preview"),
            Self::Dev => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Channel;

    #[test]
    fn parses_known_channels() {
        assert_eq!(Channel::parse("stable\n"), Channel::Stable);
        assert_eq!(Channel::parse(" preview "), Channel::Preview);
        assert_eq!(Channel::parse("dev"), Channel::Dev);
    }

    #[test]
    #[should_panic(expected = "unknown release channel")]
    fn rejects_unknown_channel() {
        let _ = Channel::parse("Stable");
    }
}
