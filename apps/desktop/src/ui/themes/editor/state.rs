use std::collections::BTreeMap;

use conv::ConvUtil as _;
use gpui_kit::component::{
    color_picker::ColorPickerState,
    input::InputState,
    searchable_list::{SearchableListItem, SearchableVec},
    select::SelectState,
};
use gpui_kit::{Entity, Hsla, Rgba, SharedString, Subscription};

use super::colors;
use crate::app::settings::FontRole;

#[derive(Clone)]
pub(super) struct Choice<T = SharedString> {
    pub(super) value: T,
    pub(super) label: SharedString,
}

impl<T> Choice<T> {
    pub(super) fn new(value: impl Into<T>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

impl<T: Clone + PartialEq> SearchableListItem for Choice<T> {
    type Value = T;
    fn title(&self) -> SharedString {
        self.label.clone()
    }
    fn value(&self) -> &T {
        &self.value
    }
}

pub(super) type Choices<T = SharedString> = SelectState<SearchableVec<Choice<T>>>;

pub(super) struct ColorRow {
    pub(super) controls: Option<ColorControls>,
    pub(super) valid: Option<String>,
    pub(super) display: String,
}

// Allocate the native picker and its subscriptions only when a row is edited.
pub(super) struct ColorControls {
    pub(super) picker: Entity<ColorPickerState>,
    pub(super) _subscriptions: Vec<Subscription>,
}

pub(super) type FontControl = Entity<Choices<Option<SharedString>>>;

pub(super) struct FontControls {
    pub(super) interface: FontControl,
    pub(super) reading: FontControl,
    pub(super) headings: FontControl,
    pub(super) code: FontControl,
}

impl FontControls {
    pub(super) fn iter(&self) -> impl Iterator<Item = (FontRole, &FontControl)> {
        [
            (FontRole::Interface, &self.interface),
            (FontRole::Reading, &self.reading),
            (FontRole::Headings, &self.headings),
            (FontRole::Code, &self.code),
        ]
        .into_iter()
    }
}

pub(super) fn color_hex(color: Hsla) -> String {
    let rgba = Rgba::from(color);
    let channel = |value: f32| {
        (value.clamp(0., 1.) * 255.)
            .round()
            .approx_as::<u8>()
            .unwrap_or(0)
    };
    let rgb = format!(
        "#{:02x}{:02x}{:02x}",
        channel(rgba.r),
        channel(rgba.g),
        channel(rgba.b)
    );
    if rgba.a < 1. {
        format!("{rgb}{:02x}", channel(rgba.a))
    } else {
        rgb
    }
}

pub(super) struct VariantControls {
    pub(super) fonts: FontControls,
    pub(super) colors: BTreeMap<String, ColorRow>,
    pub(super) _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy)]
pub(super) struct ColorOriginFilters {
    theme_defined: bool,
    component_default: bool,
}

impl ColorOriginFilters {
    pub(super) const fn includes(self, origin: colors::ColorOrigin) -> bool {
        match origin {
            colors::ColorOrigin::ThemeDefined => self.theme_defined,
            colors::ColorOrigin::ComponentDefault => self.component_default,
        }
    }

    pub(super) const fn set(&mut self, origin: colors::ColorOrigin, selected: bool) {
        match origin {
            colors::ColorOrigin::ThemeDefined => self.theme_defined = selected,
            colors::ColorOrigin::ComponentDefault => self.component_default = selected,
        }
    }

    pub(super) const fn all_selected(self) -> bool {
        self.theme_defined && self.component_default
    }
}

impl Default for ColorOriginFilters {
    fn default() -> Self {
        Self {
            theme_defined: true,
            component_default: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Category {
    Colors,
    Fonts,
    AllColors,
}

impl Category {
    pub(super) const ALL: [Self; 3] = [Self::Colors, Self::Fonts, Self::AllColors];

    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Colors => "Colors",
            Self::Fonts => "Fonts",
            Self::AllColors => "All colors",
        }
    }

    /// The group filter's choices; the first one matches every color.
    pub(super) const fn groups(self) -> &'static [&'static str] {
        match self {
            Self::AllColors => colors::FAMILIES,
            Self::Colors | Self::Fonts => colors::ESSENTIAL_GROUPS,
        }
    }

    pub(super) fn all_groups(self) -> &'static str {
        self.groups().first().copied().unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RenameTarget {
    Family,
    Variant(u64),
}

pub(super) struct RenameSession {
    pub(super) target: RenameTarget,
    pub(super) input: Entity<InputState>,
    pub(super) _subscription: Subscription,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PropertyRow {
    Color(String),
    GroupHeading(&'static str),
}
