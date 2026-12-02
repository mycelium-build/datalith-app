use super::Workspace;
use crate::workspace::sheet;
use datalith_ui::fonts::ResolvedFonts;
use datalith_ui::handler::TouchCommand;
use gpui_kit::{App, Context, Global, Window};

pub struct FontCatalog {
    platform: std::sync::Arc<dyn gpui_kit::PlatformTextSystem>,
    families: std::cell::OnceCell<Vec<String>>,
    pub(super) defaults: ResolvedFonts,
}
impl Global for FontCatalog {}
impl FontCatalog {
    pub fn install(platform: std::sync::Arc<dyn gpui_kit::PlatformTextSystem>, cx: &mut App) {
        cx.set_global(Self {
            platform,
            families: std::cell::OnceCell::new(),
            defaults: cx.global::<ResolvedFonts>().clone(),
        });
    }

    pub(super) fn usable(&self, name: &str) -> bool {
        // GPUI measures primary fonts with 'm'. Emoji and fallback-only
        // faces can be enumerated even when they cannot perform that role.
        let font = gpui_kit::font(name.to_owned());
        self.platform
            .font_id(&font)
            .ok()
            .and_then(|id| self.platform.glyph_for_char(id, 'm'))
            .is_some()
    }

    pub(super) fn families(&self) -> &[String] {
        self.families.get_or_init(|| {
            let mut names = self.platform.all_font_names();
            names.retain(|name| {
                !name.starts_with('.') && !name.trim().is_empty() && self.usable(name)
            });
            names.sort_by_cached_key(|name| name.to_lowercase());
            names.dedup();
            names
        })
    }

    pub(super) fn resolve<'a>(
        &self,
        candidates: impl IntoIterator<Item = Option<&'a str>>,
    ) -> Option<gpui_kit::SharedString> {
        first_usable(candidates, |name| self.usable(name)).map(|name| name.to_owned().into())
    }
}

fn first_usable<'a>(
    candidates: impl IntoIterator<Item = Option<&'a str>>,
    usable: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    candidates.into_iter().flatten().find(|name| usable(name))
}

#[cfg(test)]
mod tests {
    use super::first_usable;

    #[test]
    fn unavailable_saved_or_theme_fonts_fall_through_in_order() {
        let usable = |name: &str| ["Roboto", "Pixeloid Sans"].contains(&name);
        assert_eq!(
            first_usable([Some("Noto Color Emoji Flags"), Some("Roboto")], usable),
            Some("Roboto")
        );
        assert_eq!(
            first_usable([Some("Pixeloid Sans"), Some("Roboto")], usable),
            Some("Pixeloid Sans")
        );
        assert_eq!(first_usable([None, Some("Removed family")], usable), None);
    }
}

#[derive(Clone, Copy)]
pub enum Choice {
    TaskFilter,
    TaskSort,
}
impl Workspace {
    pub(crate) fn show_base_views(
        &mut self,
        path: &std::path::Path,
        views: &[(String, datalith_core::base::ViewType)],
        active: Option<&str>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        use crate::workspace::sheet::{Open, Pick, Purpose, Row, Sheet, pixel_icon};
        use datalith_core::base::ViewType;
        let (rows, picks) = views
            .iter()
            .map(|(name, kind)| {
                let icon = match kind {
                    ViewType::Table => "base",
                    ViewType::List => "menu",
                    ViewType::Cards => "image",
                    ViewType::Kanban => "layout-dashboard",
                    ViewType::Graph => "graph",
                };
                (
                    Row {
                        label: name.clone(),
                        checked: active == Some(name),
                        icon: pixel_icon(icon),
                        ..Row::default()
                    },
                    Pick::BaseView(name.clone()),
                )
            })
            .unzip();
        let sheet = Sheet {
            sections: vec![rows],
            ..Sheet::default()
        };
        w.dismiss_virtual_keyboard();
        self.present_sheet(
            Open::new(Purpose::DocumentOptions(path.to_owned()), sheet, picks),
            cx,
        );
    }

    pub(crate) fn choose(&mut self, choice: Choice, w: &Window, cx: &mut Context<Self>) {
        use crate::workspace::sheet::{Open, Purpose};

        let Some(doc) = self.current() else { return };
        let Some(choices) = doc.handler.read(cx).task_choices(cx) else {
            return;
        };
        let (sheet, picks) = task_options(choice, &choices);
        w.dismiss_virtual_keyboard();
        self.present_sheet(
            Open::new(Purpose::DocumentOptions(doc.path.clone()), sheet, picks),
            cx,
        );
    }
}

fn task_options(
    choice: Choice,
    choices: &datalith_ui::handler::TaskChoices,
) -> (sheet::Sheet, Vec<sheet::Pick>) {
    use crate::workspace::sheet::{Pick, Row, Sheet};
    let mut sections = Vec::new();
    let mut picks = Vec::new();
    let mut section_titles = Vec::new();
    let mut add = |title: &str, options: Vec<(Row, TouchCommand)>| {
        if !options.is_empty() {
            let (rows, actions): (Vec<_>, Vec<_>) = options.into_iter().unzip();
            sections.push(rows);
            picks.extend(actions.into_iter().map(Pick::DocumentCommand));
            section_titles.push(title.to_owned());
        }
    };
    let row = |label: String, checked, toggle| Row {
        label,
        checked,
        toggle,
        ..Row::default()
    };
    match choice {
        Choice::TaskFilter => {
            add(
                "Status",
                choices
                    .filters
                    .iter()
                    .take(3)
                    .enumerate()
                    .map(|(i, label)| {
                        (
                            row((*label).into(), i == choices.filter, false),
                            TouchCommand::TaskFilter(i),
                        )
                    })
                    .collect(),
            );
            add(
                "Priority",
                ['A', 'B', 'C']
                    .into_iter()
                    .map(|p| {
                        (
                            row(format!("Priority {p}"), choices.priority == Some(p), false),
                            TouchCommand::TaskPriority(p),
                        )
                    })
                    .collect(),
            );
            for (prefix, title) in [('+', "Projects"), ('@', "Contexts")] {
                add(
                    title,
                    choices
                        .tags
                        .iter()
                        .filter(|tag| tag.name.starts_with(prefix))
                        .map(|tag| {
                            (
                                row(format!("{} · {}", tag.name, tag.count), tag.selected, true),
                                TouchCommand::TaskTag(tag.name.clone()),
                            )
                        })
                        .collect(),
                );
            }
        }
        Choice::TaskSort => {
            add(
                "Sort by",
                choices
                    .sorts
                    .iter()
                    .enumerate()
                    .map(|(i, label)| {
                        (
                            row((*label).into(), i == choices.sort, false),
                            TouchCommand::TaskSort(i),
                        )
                    })
                    .collect(),
            );
            add(
                "",
                vec![(
                    row("Reverse order".into(), choices.descending, true),
                    TouchCommand::ReverseTaskSort,
                )],
            );
        }
    }
    let sheet = Sheet {
        sections,
        section_titles,
        ..Sheet::default()
    };
    (sheet, picks)
}
