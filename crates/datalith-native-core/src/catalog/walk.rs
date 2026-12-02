//! The parity walk (architecture §12.7): the states both apps are put in, and per screen and per
//! surface the entries they must show there, in order.
//!
//! Debug builds only: the module exists under the `parity-walk` feature, which build-core.sh turns
//! on for `debug` only, and under `test-support` for the host tests. A release build has neither
//! the walk states nor `Action::ParityShow`.

use serde_json::{Value, json};

use super::{Capabilities, Context, Placement, ScreenId, SurfaceId, layout_name, placements};
use crate::view::LayoutClass;

/// A state of the parity walk: what both apps must show once the core is put in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkSpec {
    pub key: &'static str,
    pub screen: ScreenId,
    pub writable: bool,
    pub layout: LayoutClass,
    pub keyboard_up: bool,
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
        }
    }

    /// Each surface of the step's screen, in the screen's order, with the placements both apps
    /// must show on it, in catalog order. A surface with nothing to show is listed, empty: an app
    /// that shows an entry there fails as surely as one that leaves an entry out.
    #[must_use]
    pub fn surfaces(&self) -> Vec<(SurfaceId, Vec<Placement>)> {
        let context = self.context();
        self.screen
            .surfaces()
            .iter()
            .map(|surface| {
                let shown = placements(*surface)
                    .into_iter()
                    .filter(|placement| placement.command.spec().availability.holds(&context))
                    .collect();
                (*surface, shown)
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

/// An entry a walk step must show: what the shell's walk test reads back from the screen.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct WalkItem {
    pub key: String,
    pub group: u8,
    pub order: u16,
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
                .surfaces()
                .into_iter()
                .map(|(surface, shown)| WalkSurface {
                    surface,
                    key: surface.key().to_owned(),
                    items: shown
                        .iter()
                        .map(|placement| WalkItem {
                            key: placement.command.spec().key.to_owned(),
                            group: placement.group,
                            order: placement.order,
                        })
                        .collect(),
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
                            json!({ "key": item.key, "group": item.group, "order": item.order })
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
                "surfaces": surfaces,
            })
        })
        .collect()
}
