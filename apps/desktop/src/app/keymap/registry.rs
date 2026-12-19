use std::collections::BTreeMap;

use gpui_kit::{App, KeyBinding, KeyBindingContextPredicate, KeyContext};

use super::definitions::{self, PLACES, ShortcutDefinition};
use super::keystroke::{normalize_binding, parse_keystroke, same_binding};
use super::{Shortcut, ShortcutZone};
use crate::app::settings::ShortcutOverride;

/// The keys of a shortcut, `None` when removed, and the zone they apply in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Binding {
    pub(super) keys: Option<String>,
    pub(super) zone: ShortcutZone,
}

pub struct ShortcutRegistry {
    bindings: Vec<Binding>,
}

impl ShortcutRegistry {
    pub(crate) fn new() -> Self {
        let overrides = crate::app::settings::snapshot().shortcut_overrides;
        Self {
            bindings: effective_bindings(&overrides),
        }
    }

    pub(crate) fn shortcuts(&self) -> Vec<Shortcut> {
        definitions::all()
            .zip(&self.bindings)
            .map(|(definition, binding)| Shortcut {
                id: definition.id,
                category: definition.category,
                description: definition.description,
                binding: binding.keys.clone(),
                zone: binding.zone,
                zones: definition.zones,
            })
            .collect()
    }

    pub(crate) fn binding_for(&self, id: &str) -> Option<&str> {
        definitions::all()
            .position(|definition| definition.id == id)
            .and_then(|index| self.bindings.get(index))
            .and_then(|binding| binding.keys.as_deref())
    }

    pub(crate) fn set(&mut self, id: &str, binding: &str, cx: &mut App) -> anyhow::Result<()> {
        let keys = normalize_binding(binding)
            .ok_or_else(|| anyhow::anyhow!("That key combination is not supported."))?;
        self.update_one(id, |binding| binding.keys = Some(keys), cx)
    }

    /// Where the shortcut `id` would apply but another binding wins its keys.
    pub(crate) fn shadowed_places(&self, id: &str, cx: &App) -> Vec<&'static str> {
        let Some((definition, binding)) = definitions::all()
            .zip(&self.bindings)
            .find(|(definition, _)| definition.id == id)
        else {
            return Vec::new();
        };
        let (Some(keys), Some(predicate)) =
            (binding.keys.as_deref(), definition.predicate(binding))
        else {
            return Vec::new();
        };
        let (Ok(keystroke), Ok(predicate)) = (
            parse_keystroke(keys),
            KeyBindingContextPredicate::parse(&predicate),
        ) else {
            return Vec::new();
        };
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        PLACES
            .iter()
            .filter(|(_, stack)| {
                let stack = stack
                    .iter()
                    .filter_map(|context| KeyContext::parse(context).ok())
                    .collect::<Vec<_>>();
                predicate.depth_of(&stack).is_some()
                    && keymap
                        .bindings_for_input(std::slice::from_ref(&keystroke), &stack)
                        .0
                        .first()
                        .is_none_or(|winner| winner.action().name() != definition.action_name)
            })
            .map(|(place, _)| *place)
            .collect()
    }

    pub(crate) fn set_zone(
        &mut self,
        id: &str,
        zone: ShortcutZone,
        cx: &mut App,
    ) -> anyhow::Result<()> {
        self.update_one(id, |binding| binding.zone = zone, cx)
    }

    pub(crate) fn remove(&mut self, id: &str, cx: &mut App) -> anyhow::Result<()> {
        self.update_one(id, |binding| binding.keys = None, cx)
    }

    pub(crate) fn reset(&mut self, id: &str, cx: &mut App) -> anyhow::Result<()> {
        let Some(definition) = definitions::all().find(|definition| definition.id == id) else {
            anyhow::bail!("Unknown shortcut.");
        };
        let default = definition.default_binding();
        self.update_one(id, |binding| *binding = default, cx)
    }

    pub(crate) fn reset_all(&mut self, cx: &mut App) -> anyhow::Result<()> {
        self.replace(default_bindings(), cx)
    }

    fn update_one(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Binding),
        cx: &mut App,
    ) -> anyhow::Result<()> {
        let Some((index, definition)) = definitions::all()
            .enumerate()
            .find(|(_, definition)| definition.id == id)
        else {
            anyhow::bail!("Unknown shortcut.");
        };
        let mut next = self.bindings.clone();
        let Some(mut binding) = next.get(index).cloned() else {
            anyhow::bail!("Unknown shortcut.");
        };
        change(&mut binding);
        if !definition.zones.contains(&binding.zone) {
            anyhow::bail!("This action is unavailable in that context.");
        }
        assign(&mut next, index, binding);
        self.replace(next, cx)
    }

    fn replace(&mut self, next: Vec<Binding>, cx: &mut App) -> anyhow::Result<()> {
        self.bindings = next;
        let persistence =
            crate::app::settings::set_shortcut_overrides(overrides_for(&self.bindings));
        self.install(cx);
        crate::app::menus::install(cx);
        persistence
    }

    /// Rebuilds the keymap with these shortcuts after every other binding,
    /// which keep their order. Unlike adding `Unbind` entries, this also
    /// removes a shortcut that moves to a context of another depth.
    pub(super) fn install(&self, cx: &mut App) {
        let shortcuts = definitions::all()
            .zip(&self.bindings)
            .filter_map(|(definition, binding)| {
                let keys = binding.keys.as_deref()?;
                (definition.make_binding)(keys, &definition.predicate(binding)?, cx)
            })
            .collect::<Vec<_>>();
        let others = other_bindings(cx.key_bindings().borrow().bindings());
        cx.clear_key_bindings();
        cx.bind_keys(others.into_iter().chain(shortcuts));
    }
}

/// The bindings that don't belong to a Datalith shortcut, in keymap order.
fn other_bindings<'a>(bindings: impl Iterator<Item = &'a KeyBinding>) -> Vec<KeyBinding> {
    bindings
        .filter(|binding| {
            let name = binding.action().name();
            definitions::all().all(|definition| definition.action_name != name)
        })
        .cloned()
        .collect()
}

fn default_bindings() -> Vec<Binding> {
    definitions::all()
        .map(ShortcutDefinition::default_binding)
        .collect()
}

fn overrides_for(bindings: &[Binding]) -> BTreeMap<String, ShortcutOverride> {
    definitions::all()
        .zip(bindings)
        .filter(|(definition, binding)| !definition.is_default(binding))
        .map(|(definition, binding)| {
            let shortcut = ShortcutOverride {
                keys: binding.keys.clone(),
                zone: (binding.zone != definition.zone).then(|| binding.zone.id().to_owned()),
            };
            (definition.id.to_owned(), shortcut)
        })
        .collect()
}

/// Applies saved overrides to the defaults. Invalid keys are ignored, and a
/// zone the action can't act in falls back to its default zone.
fn effective_bindings(overrides: &BTreeMap<String, ShortcutOverride>) -> Vec<Binding> {
    let mut bindings = default_bindings();
    for (index, definition) in definitions::all().enumerate() {
        let Some(shortcut) = overrides.get(definition.id) else {
            continue;
        };
        let keys = match shortcut.keys.as_deref() {
            // Built-in keys such as Ctrl+Tab can be saved with a custom zone.
            Some(keys) if same_binding(keys, definition.binding) => {
                Some(definition.binding.to_owned())
            }
            Some(keys) => match normalize_binding(keys) {
                Some(keys) => Some(keys),
                None => continue,
            },
            None => None,
        };
        let zone = shortcut
            .zone
            .as_deref()
            .and_then(ShortcutZone::from_id)
            .filter(|zone| definition.zones.contains(zone))
            .unwrap_or(definition.zone);
        assign(&mut bindings, index, Binding { keys, zone });
    }

    bindings
}

/// Give `index` its binding, removing the keys from any other shortcut in
/// the same zone.
fn assign(bindings: &mut [Binding], index: usize, binding: Binding) {
    if let Some(keys) = binding.keys.as_deref() {
        for (other_index, other) in bindings.iter_mut().enumerate() {
            if other_index != index
                && other.zone == binding.zone
                && other
                    .keys
                    .as_deref()
                    .is_some_and(|other| same_binding(other, keys))
            {
                other.keys = None;
            }
        }
    }
    if let Some(current) = bindings.get_mut(index) {
        *current = binding;
    }
}
