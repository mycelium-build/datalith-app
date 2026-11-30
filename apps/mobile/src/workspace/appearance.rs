use super::Workspace;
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

/// The last choice of a sort sheet.
const REVERSE_ORDER: &str = "Reverse order";

#[derive(Clone)]
pub enum Choice {
    /// Commands shown in a native action sheet, acting on `target`.
    Actions {
        title: String,
        target: Option<std::path::PathBuf>,
        commands: Vec<super::super::Command>,
    },
    /// Which tasks a task list shows.
    TaskFilter,
    /// The order of a task list; its last choice reverses it.
    TaskSort,
}
impl Workspace {
    pub(crate) fn choose(&mut self, choice: Choice, w: &Window, cx: &mut Context<Self>) {
        let (title, items, current): (&str, Vec<String>, Option<String>) = match choice {
            Choice::Actions {
                ref title,
                ref commands,
                ref target,
            } => {
                let items: Vec<super::super::Item> = commands.iter().map(|c| c.item()).collect();
                w.dismiss_virtual_keyboard();
                let labels = items.iter().map(|i| i.label.to_owned()).collect();
                let anchor = w.mouse_position();
                let detail = target.as_deref().and_then(|t| self.file_detail(t));
                match crate::commands::actions(title, detail.as_deref(), &items, anchor) {
                    Ok(()) => {
                        self.choice = Some((choice, labels));
                        // The row of the menu stays highlighted.
                        cx.notify();
                    }
                    Err(e) => {
                        self.message = Some(e.to_string());
                        cx.notify();
                    }
                }
                return;
            }
            Choice::TaskFilter | Choice::TaskSort => {
                let Some(choices) = self
                    .current()
                    .and_then(|doc| doc.handler.read(cx).task_choices(cx))
                else {
                    return;
                };
                let owned = |labels: &[&str]| labels.iter().map(|l| (*l).to_owned()).collect();
                if matches!(choice, Choice::TaskFilter) {
                    let items: Vec<String> = owned(&choices.filters);
                    let current = items.get(choices.filter).cloned();
                    ("Show", items, current)
                } else {
                    let mut items: Vec<String> = owned(&choices.sorts);
                    let current = items.get(choices.sort).cloned();
                    items.push(REVERSE_ORDER.into());
                    ("Sort by", items, current)
                }
            }
        };
        let active = items
            .iter()
            .position(|v| Some(v) == current.as_ref())
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(-1);
        w.dismiss_virtual_keyboard();
        match crate::commands::show(title, &items, active) {
            Ok(()) => self.choice = Some((choice, items)),
            Err(e) => {
                self.message = Some(e.to_string());
                cx.notify();
            }
        }
    }
    pub fn accept_choice(&mut self, index: i32, w: &mut Window, cx: &mut Context<Self>) {
        let Some((choice, items)) = self.choice.take() else {
            return;
        };
        // A cancelled menu releases the highlight of its row.
        cx.notify();
        let Some(value) = usize::try_from(index).ok().and_then(|ix| items.get(ix)) else {
            return;
        };
        match choice {
            Choice::Actions {
                target, commands, ..
            } => {
                if let Some(command) = usize::try_from(index).ok().and_then(|i| commands.get(i)) {
                    self.run(*command, target, w, cx);
                }
            }
            Choice::TaskFilter | Choice::TaskSort => {
                let Ok(index) = usize::try_from(index) else {
                    return;
                };
                let command = if matches!(choice, Choice::TaskFilter) {
                    TouchCommand::TaskFilter(index)
                } else if value == REVERSE_ORDER {
                    TouchCommand::ReverseTaskSort
                } else {
                    TouchCommand::TaskSort(index)
                };
                self.touch_command(command, w, cx);
            }
        }
    }
}
