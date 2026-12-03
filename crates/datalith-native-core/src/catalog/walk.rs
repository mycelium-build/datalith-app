//! The parity walk (architecture §12.7): the states both apps are put in, and per screen and per
//! surface the entries they must show there, in order.
//!
//! Debug builds only: the module exists under the `parity-walk` feature, which build-core.sh turns
//! on for `debug` only, and under `test-support` for the host tests. A release build has neither
//! the walk states nor `Action::ParityShow`.

use serde_json::{Value, json};

use super::{
    Capabilities, CommandId, Context, ItemModel, Placement, ScreenId, SurfaceId, layout_name,
    placements,
};
use crate::IconId;
use crate::strings::{self, FALLBACK};
use crate::view::LayoutClass;

/// The vault a walk state is prepared on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalkVault {
    /// None open: the first run.
    None,
    /// A fresh, writable copy of the bundled docs vault.
    Copy,
    /// The bundled docs vault itself, read-only.
    Documentation,
}

/// A state of the parity walk: what both apps must show once the core is put in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkSpec {
    pub key: &'static str,
    pub screen: ScreenId,
    pub vault: WalkVault,
    pub writable: bool,
    pub layout: LayoutClass,
    pub keyboard_up: bool,
    /// The current file, vault-relative.
    pub current: Option<&'static str>,
    /// The sheet open over the screen, one of its `sheets()`.
    pub sheet: Option<SurfaceId>,
    /// What the sheet acts on: a file or folder action sheet's row, vault-relative; a link
    /// sheet's link, as written.
    pub target: Option<&'static str>,
    /// The commands the step shows greyed; every other entry is enabled.
    pub disabled: &'static [CommandId],
    /// The commands the step shows marked (the accent dot of an active filter).
    pub marked: &'static [CommandId],
    /// A wiki link being typed at the end of the note, the caret after it, in an editing step:
    /// its suggestions replace the keyboard bar's keys. The editor holds it unsaved.
    pub typed: Option<&'static str>,
}

impl WalkSpec {
    /// The context the step's entries are evaluated in, with only what both platforms give.
    #[must_use]
    pub const fn context(&self) -> Context {
        Context {
            capabilities: Capabilities::BOTH,
            writable: self.writable,
            layout: self.layout,
            screen: Some(self.screen),
            keyboard_up: self.keyboard_up,
            suggesting: self.typed.is_some(),
        }
    }

    /// The surfaces the step shows: its screen's that show in its context, in order, then its sheet's, then those drawn
    /// inside its sheet (a recent vault row's actions in the switcher).
    #[must_use]
    pub fn surface_ids(&self) -> Vec<SurfaceId> {
        let context = self.context();
        self.screen
            .surfaces()
            .iter()
            .copied()
            .filter(|surface| surface.shown(&context))
            .chain(self.sheet)
            .chain(
                self.sheet
                    .into_iter()
                    .flat_map(|sheet| sheet.inside().iter().copied()),
            )
            .collect()
    }

    /// Each surface of the step ([`Self::surface_ids`]) with the placements both apps must show on
    /// it, in catalog order. A surface with nothing to show is listed, empty: an app that shows an
    /// entry there fails as surely as one that leaves an entry out.
    #[must_use]
    pub fn surfaces(&self) -> Vec<(SurfaceId, Vec<Placement>)> {
        let context = self.context();
        self.surface_ids()
            .into_iter()
            .map(|surface| {
                let shown = placements(surface)
                    .into_iter()
                    .filter(|placement| placement.shown(&context))
                    .collect();
                (surface, shown)
            })
            .collect()
    }

    /// Each surface of the step's screen with the complete item both apps must show for each
    /// entry: command, label, icon, enabled, marked, group and order, all taken from the catalog
    /// and the step, never from the code that builds the items.
    #[must_use]
    pub fn expected(&self) -> Vec<(SurfaceId, Vec<ItemModel>)> {
        self.surfaces()
            .into_iter()
            .map(|(surface, shown)| {
                let models = shown
                    .iter()
                    .map(|placement| {
                        let spec = placement.command.spec();
                        ItemModel {
                            command: placement.command,
                            label: spec.label,
                            icon: spec.icon,
                            enabled: !self.disabled.contains(&placement.command),
                            marked: self.marked.contains(&placement.command),
                            group: placement.group,
                            order: placement.order,
                        }
                    })
                    .collect();
                (surface, models)
            })
            .collect()
    }

    /// Every key the step shows, on all its surfaces. Only for coverage: what an app shows is
    /// compared surface by surface, with [`WalkSpec::surfaces`].
    #[must_use]
    pub fn keys(&self) -> Vec<&'static str> {
        self.surfaces()
            .into_iter()
            .flat_map(|(_, shown)| shown)
            .map(|placement| placement.command.spec().key)
            .collect()
    }
}

/// An entry a walk step must show, whole: what the shell's walk test reads back from the screen.
///
/// The device walk (S1) finds each entry by `key` (its accessibility identifier or test tag) and
/// reads its accessibility label, which must be `label`, and its enabled state; the host walk
/// compares every field. The walk runs in English.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct WalkItem {
    pub key: String,
    pub command: CommandId,
    /// The label's key in `strings/<language>.toml`, for the report.
    pub label_key: String,
    /// The label, resolved: the entry's accessibility label.
    pub label: String,
    pub icon: IconId,
    pub enabled: bool,
    pub marked: bool,
    pub group: u8,
    pub order: u16,
}

impl WalkItem {
    fn of(model: ItemModel) -> Self {
        Self {
            key: model.command.spec().key.to_owned(),
            command: model.command,
            label_key: model.label.key().to_owned(),
            label: strings::text(model.label, FALLBACK).to_owned(),
            icon: model.icon,
            enabled: model.enabled,
            marked: model.marked,
            group: model.group,
            order: model.order,
        }
    }
}

/// One surface of a walk step, with its entries in the order the app must show them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct WalkSurface {
    pub surface: SurfaceId,
    pub key: String,
    pub items: Vec<WalkItem>,
}

/// A step of the parity walk.
///
/// The shell's walk test dispatches `Action::ParityShow { step: key }` and reports, per surface,
/// the entries it finds on screen, which must be `surfaces`. The report keeps the step and
/// surface boundaries: an entry on the wrong surface, a surface shown empty or a different order
/// fails as a missing entry does.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct WalkStep {
    pub key: String,
    pub screen: ScreenId,
    pub surfaces: Vec<WalkSurface>,
}

impl From<&WalkSpec> for WalkStep {
    fn from(spec: &WalkSpec) -> Self {
        Self {
            key: spec.key.to_owned(),
            screen: spec.screen,
            surfaces: spec
                .expected()
                .into_iter()
                .map(|(surface, models)| WalkSurface {
                    surface,
                    key: surface.key().to_owned(),
                    items: models.into_iter().map(WalkItem::of).collect(),
                })
                .collect(),
        }
    }
}

/// The walk as the shells' walk tests get it.
#[must_use]
pub fn steps() -> Vec<WalkStep> {
    super::WALK.iter().map(WalkStep::from).collect()
}

/// The walk steps, as the manifest records them: per step, per surface, the entries in order.
pub(super) fn manifest() -> Vec<Value> {
    super::WALK
        .iter()
        .map(|spec| {
            let surfaces: Vec<Value> = WalkStep::from(spec)
                .surfaces
                .iter()
                .map(|surface| {
                    let items: Vec<Value> = surface
                        .items
                        .iter()
                        .map(|item| {
                            json!({
                                "key": item.key,
                                "label": item.label_key,
                                "icon": item.icon.name(),
                                "enabled": item.enabled,
                                "marked": item.marked,
                                "group": item.group,
                                "order": item.order,
                            })
                        })
                        .collect();
                    json!({ "surface": surface.key, "items": items })
                })
                .collect();
            json!({
                "key": spec.key,
                "screen": spec.screen.name(),
                "writable": spec.writable,
                "layout": layout_name(spec.layout),
                "keyboard_up": spec.keyboard_up,
                "typed": spec.typed,
                "vault": format!("{:?}", spec.vault),
                "current": spec.current,
                "sheet": spec.sheet.map(SurfaceId::name),
                "target": spec.target,
                "surfaces": surfaces,
            })
        })
        .collect()
}
