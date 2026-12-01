use super::Workspace;
use crate::workspace::sheet;
use datalith_ui::fonts::ResolvedFonts;
use datalith_ui::handler::TouchCommand;
use gpui_kit::{App, Context, Global, Window};

pub struct FontCatalog {
    pub(super) families: Vec<String>,
    pub(super) defaults: ResolvedFonts,
}
impl Global for FontCatalog {}
impl FontCatalog {
    pub fn install(cx: &mut App) {
        let mut families = cx.text_system().all_font_names();
        families.retain(|f| !f.starts_with('.') && !f.trim().is_empty());
        families.sort_by_cached_key(|f| f.to_lowercase());
        families.dedup();
        cx.set_global(Self {
            families,
            defaults: cx.global::<ResolvedFonts>().clone(),
        });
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
