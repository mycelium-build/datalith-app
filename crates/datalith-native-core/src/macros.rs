//! Enum declarations that also list their variants, so the parity checks can name every variant a
//! shell must handle (architecture §12.2, §12.7) without a second, hand-kept list.

/// The variants of an enum, as the Rust source names them.
pub trait Variants {
    /// The enum's name, which is also its name in the bindings and its registry file's name.
    const NAME: &'static str;
    /// Every variant, in declaration order.
    const VARIANTS: &'static [&'static str];
    /// No variant carries fields: `UniFFI` generates a Swift enum and a Kotlin `enum class`
    /// (`Kind.SCREAMING_CASE`). Otherwise Kotlin gets a sealed class (`Kind.UpperCamel`).
    const FLAT: bool;
}

/// An enum whose variants may carry named fields, with its [`Variants`].
macro_rules! listed_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $(
                $(#[$vmeta:meta])*
                $variant:ident $({ $($(#[$fmeta:meta])* $field:ident : $ty:ty),+ $(,)? })?
            ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        pub enum $name {
            $($(#[$vmeta])* $variant $({ $($(#[$fmeta])* $field: $ty),+ })?,)+
        }

        impl $crate::macros::Variants for $name {
            const NAME: &'static str = stringify!($name);
            const VARIANTS: &'static [&'static str] = &[$(stringify!($variant),)+];
            const FLAT: bool = true $($(&& listed_enum!(@fields $($field)+))?)+;
        }
    };
    (@fields $($field:ident)+) => {
        false
    };
}

/// An enum of unit variants, with its [`Variants`], `ALL` and `name()`.
macro_rules! flat_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($(#[$vmeta:meta])* $variant:ident,)+
        }
    ) => {
        listed_enum! {
            $(#[$meta])*
            pub enum $name {
                $($(#[$vmeta])* $variant,)+
            }
        }

        impl $name {
            /// Every variant, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The variant's name, as `fixtures/parity/manifest.json` records it.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)+
                }
            }
        }
    };
}
