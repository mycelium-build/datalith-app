//! One search field for the whole vault, on the desktop's engine: it
//! matches names and contents, and lists one ranked list with each score.
use super::Workspace;
use datalith_ui::search as engine;
use datalith_vault::search::SearchHit;
use datalith_vault::{CatalogState, source};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, list::ListItem, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Subscription, Task, Window, div, px};
use std::path::{Path, PathBuf};

const RECENT_LIMIT: usize = 20;
/// The height of a row, the least a finger needs.
const ROW_HEIGHT: f32 = 44.;

/// The search field shared by every folder, and what it found.
pub struct SearchState {
    pub input: Entity<InputState>,
    pub task: Option<Task<()>>,
    /// Best first, as the engine ranks them.
    pub hits: Vec<SearchHit>,
    /// While the empty field has focus, recent documents replace the folder.
    pub focused: bool,
    /// Absolute paths, most recently used first.
    pub recent: Vec<PathBuf>,
    _events: Subscription,
}

impl SearchState {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let events = cx.subscribe_in(&input, window, |view, _, event, window, cx| match event {
            InputEvent::Change => view.search_changed(cx),
            InputEvent::Focus | InputEvent::Blur => {
                view.search.focused = matches!(event, InputEvent::Focus);
                cx.notify();
            }
            // The results are already listed: Return puts the keyboard away.
            InputEvent::PressEnter { .. } => window.dismiss_virtual_keyboard(),
        });
        Self {
            input,
            task: None,
            hits: Vec::new(),
            focused: false,
            recent: Vec::new(),
            _events: events,
        }
    }

    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }
}

/// The note to offer creating for `query`, as in a quick switcher: none when
/// the query is not a plain file name or a file found already has that name.
pub fn creatable_name<'a>(
    query: &str,
    found: impl IntoIterator<Item = &'a Path>,
) -> Option<String> {
    let query = query.trim();
    if query.is_empty() || query.starts_with('.') || query.contains(['/', '\\']) {
        return None;
    }
    let taken = found.into_iter().any(|path| {
        let name = path.file_name().map_or_default(|n| n.to_string_lossy());
        let stem = path.file_stem().map_or_default(|n| n.to_string_lossy());
        name.eq_ignore_ascii_case(query) || stem.eq_ignore_ascii_case(query)
    });
    (!taken).then(|| query.to_owned())
}

/// Most recently used first, without duplicates.
pub fn remember(recent: &mut Vec<PathBuf>, path: PathBuf) {
    recent.retain(|p| *p != path);
    recent.insert(0, path);
    recent.truncate(RECENT_LIMIT);
}

impl Workspace {
    /// Searches the vault for what the field holds, off the main thread.
    pub(crate) fn search_changed(&mut self, cx: &mut Context<Self>) {
        self.schedule_session_save(cx);
        self.search.task = None;
        self.search.hits.clear();
        cx.notify();
        let query = self.search.query(cx);
        let Some(catalog) = self.catalog.clone().filter(|_| engine::searchable(&query)) else {
            return;
        };
        self.search.task = Some(cx.spawn(async move |this, cx| {
            let hits = cx
                .background_spawn(async move { engine::run(Some(&catalog), &query) })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.search.hits = hits;
                s.search.task = None;
                cx.notify();
            });
        }));
    }

    /// What a query finds: a note to create by its name, then every file
    /// found, best first, or why there is none.
    pub(crate) fn search_rows(&self, query: &str, cx: &Context<Self>) -> Vec<AnyElement> {
        let search = &self.search;
        let mut rows = Vec::new();
        let writable = self.root.as_ref().is_some_and(|r| !source::is_read_only(r));
        if writable
            && search.task.is_none()
            && let Some(name) =
                creatable_name(query, search.hits.iter().map(|hit| hit.path.as_path()))
        {
            rows.push(Self::create_row(name, cx).into_any_element());
        }
        let max_score = engine::max_score(&search.hits);
        for hit in &search.hits {
            rows.push(self.result_row(&hit.path, Some((hit, max_score)), cx));
        }
        let indexing = self
            .catalog
            .as_ref()
            .is_some_and(|c| c.state() == CatalogState::Syncing);
        let notice = if search.task.is_some() {
            Some("Searching…")
        } else if search.hits.is_empty() && indexing && engine::searchable(query) {
            Some("Indexing…")
        } else {
            engine::hint(query, !search.hits.is_empty())
        };
        if let Some(text) = notice {
            rows.push(
                div()
                    .p_2()
                    .text_color(cx.theme().muted_foreground)
                    .whitespace_normal()
                    .child(text)
                    .into_any_element(),
            );
        }
        rows
    }

    /// Creates a note named after the query, like a quick switcher.
    fn create_row(name: String, cx: &Context<Self>) -> impl IntoElement + use<> {
        let large = datalith_ui::touch::accessibility_text(cx);
        let label = format!("Create “{name}”");
        ListItem::new("search-create")
            .w_full()
            .flex_none()
            .min_h(px(ROW_HEIGHT))
            .px_2()
            .accessibility_label(label.clone())
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .items_start()
                    .child(row_icon(Icon::new(IconName::Plus), large))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py_1()
                            .map(|el| {
                                if large {
                                    el.whitespace_normal()
                                } else {
                                    el.truncate()
                                }
                            })
                            .child(label),
                    ),
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                v.close_search(w, cx);
                v.create_note_named(&name, w, cx);
            }))
    }

    /// A file found, or opened lately when `hit` is `None`: its name, its
    /// folder, the score of the match and the excerpt that matched. A touch
    /// opens it in place of what is shown, with no way back: search, like
    /// the sidebar, is where places start.
    pub(crate) fn result_row(
        &self,
        path: &Path,
        hit: Option<(&SearchHit, f32)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let large = datalith_ui::touch::accessibility_text(cx);
        let muted = cx.theme().muted_foreground;
        let label = super::title(path);
        let parent = self.parent_label(path);
        let icon = Icon::new(self.registry.config_for(Some(path)).icon);
        let score = hit.map(|(hit, _)| engine::score_label(hit.score));
        let accessibility = [Some(label.clone()), parent.clone(), score.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
        let snippet = hit
            .map(|(hit, _)| hit)
            .filter(|hit| !hit.snippet.trim().is_empty())
            .map(|hit| {
                div()
                    .text_sm()
                    .text_color(muted)
                    .whitespace_normal()
                    .line_clamp(2)
                    .child(engine::snippet(hit, cx))
            });
        let title = h_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .items_start()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!large, gpui_kit::Styled::truncate)
                    .when(large, |el| el.whitespace_normal().line_clamp(3))
                    .child(label),
            )
            // Quiet beside the name: the order already ranks the results.
            // At accessibility sizes the name keeps the width, and the score
            // goes under it, after the folder.
            .children(
                score
                    .clone()
                    .filter(|_| !large)
                    .map(|score| div().flex_none().text_xs().text_color(muted).child(score)),
            );
        let meta = if large {
            Some(
                [parent, score]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
            )
            .filter(|meta| !meta.is_empty())
        } else {
            parent
        };
        let target = path.to_owned();
        let active = self.active.as_deref() == Some(path);
        ListItem::new(gpui_kit::SharedString::from(format!(
            "search:{}",
            path.display()
        )))
        .w_full()
        .flex_none()
        .min_h(px(ROW_HEIGHT))
        .px_2()
        .when(active, |row| row.bg(cx.theme().selection))
        .accessibility_label(accessibility)
        .child(
            h_flex()
                .w_full()
                .gap_3()
                .items_start()
                .child(row_icon(icon, large))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .py_1()
                        .child(title)
                        .children(meta.map(|meta| {
                            div()
                                .text_xs()
                                .text_color(muted)
                                .map(|el| {
                                    if large {
                                        el.whitespace_normal()
                                    } else {
                                        el.truncate()
                                    }
                                })
                                .child(meta)
                        }))
                        .children(snippet),
                ),
        )
        .on_click(cx.listener(move |v, _, w, cx| v.open_from_sidebar(target.clone(), w, cx)))
        .into_any_element()
    }
}

/// A row's icon beside its name, however many lines follow it: an empty
/// line of text gives the icon the name's height.
fn row_icon(icon: Icon, large: bool) -> impl IntoElement {
    h_flex()
        .flex_none()
        .py_1()
        .items_center()
        .child(if large {
            icon.size(px(24.))
        } else {
            icon.size_4()
        })
        .child(div().w_0().overflow_hidden().child("\u{200B}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_name_can_be_created_but_an_existing_one_opens() {
        let found = [
            PathBuf::from("v/Deep Work.md"),
            PathBuf::from("v/Library.base"),
        ];
        let found = || found.iter().map(PathBuf::as_path);
        assert_eq!(creatable_name(" Ideas ", found()), Some("Ideas".to_owned()));
        assert_eq!(creatable_name("deep work", found()), None);
        assert_eq!(creatable_name("Library.base", found()), None);
        assert_eq!(creatable_name("a/b", found()), None);
        assert_eq!(creatable_name(".hidden", found()), None);
        assert_eq!(creatable_name("  ", found()), None);
    }

    #[test]
    fn recents_are_in_order_of_use() {
        let mut recent = Vec::new();
        for p in ["a", "b", "a", "c"] {
            remember(&mut recent, p.into());
        }
        assert_eq!(recent, [PathBuf::from("c"), "a".into(), "b".into()]);
    }
}

#[cfg(test)]
mod catalog_tests {
    use datalith_ui::search as engine;
    use datalith_vault::VaultCatalog;

    fn synced(root: &std::path::Path) -> anyhow::Result<VaultCatalog> {
        let catalog = VaultCatalog::open(root, datalith_core::file_types::registered_file_types())?;
        let start = std::time::Instant::now();
        while catalog.state() == datalith_vault::CatalogState::Syncing
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(catalog)
    }

    /// Mobile asks the desktop's engine: the same query finds the same
    /// files in the same order with the same scores, names and contents in
    /// one list.
    #[test]
    fn the_same_query_finds_what_desktop_finds() -> anyhow::Result<()> {
        crate::test_environment();
        let vault = tempfile::tempdir()?;
        std::fs::write(vault.path().join("Persimmon.md"), "# Orchard\n\nFruit.\n")?;
        std::fs::write(
            vault.path().join("Garden.md"),
            "# Garden\n\nThe persimmon tree ripens in autumn.\n",
        )?;
        std::fs::write(vault.path().join("Other.md"), "Nothing here.\n")?;
        let catalog = synced(vault.path())?;
        let hits = engine::run(Some(&catalog), " persimmon ");
        let desktop = catalog.search("persimmon");
        let key = |h: &datalith_vault::search::SearchHit| (h.path.clone(), h.score.to_bits());
        anyhow::ensure!(
            hits.iter().map(key).eq(desktop.iter().map(key)),
            "{hits:?} != {desktop:?}"
        );
        let paths: Vec<_> = hits.iter().filter_map(|h| h.path.file_name()).collect();
        anyhow::ensure!(
            paths.contains(&"Persimmon.md".as_ref()) && paths.contains(&"Garden.md".as_ref()),
            "names and contents in one list: {paths:?}"
        );
        anyhow::ensure!(hits.is_sorted_by(|a, b| a.score >= b.score));
        let garden = hits.iter().find(|h| h.path.ends_with("Garden.md"));
        let garden = garden.ok_or_else(|| anyhow::anyhow!("no content hit"))?;
        anyhow::ensure!(garden.snippet.contains("persimmon") && !garden.highlights.is_empty());
        anyhow::ensure!(engine::run(Some(&catalog), "pe").is_empty());
        Ok(())
    }
}
