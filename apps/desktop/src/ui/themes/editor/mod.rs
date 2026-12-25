//! Retained controls for one custom theme family. Valid edits go straight to the library.

mod color_editing;
mod color_list;
mod colors;
mod fonts;
mod lifecycle;
mod regions;
mod render;
mod roles;
mod state;
mod variants;

use std::{collections::BTreeMap, rc::Rc};

use gpui_kit::component::{
    IndexPath,
    input::{InputEvent, InputState},
    searchable_list::SearchableVec,
    select::{SelectEvent, SelectState},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, ListAlignment, ListState,
    ScrollHandle, SharedString, Subscription, Window,
};

use self::state::{
    Category, Choice, Choices, ColorOriginFilters, ColorRow, FontControls, PropertyRow,
    RenameSession, RenameTarget, VariantControls,
};
use crate::app::{
    fonts::FontCatalog,
    settings::FontRole,
    themes::{self, ResolvedAppearance, ThemeDocument, ThemeLibrary},
};

pub struct ThemeEditor {
    family_id: u64,
    edited: u64,
    controls: VariantControls,
    category: Category,
    show_preview: bool,
    /// The color token being edited in the `edited` variant.
    active_color: Option<String>,
    preview: Option<Rc<ResolvedAppearance>>,
    /// Every variant's resolved colors and fonts, shared by the miniatures.
    variant_miniatures: BTreeMap<u64, Entity<variants::VariantMiniature>>,
    preview_pane: Entity<super::preview::ThemePreview>,
    /// Created right after the editor, since they observe it.
    regions: Option<regions::EditorRegions>,
    scroll: ScrollHandle,
    color_list: ListState,
    /// The Colors category's header and cards.
    roles_list: ListState,
    property_rows: Vec<PropertyRow>,
    color_query: Entity<InputState>,
    color_group: Entity<Choices>,
    color_origins: ColorOriginFilters,
    _group_subscription: Subscription,
    rem_size: gpui_kit::Pixels,
    _query_subscription: Subscription,
    error: Option<String>,
    rename: Option<RenameSession>,
    focus: FocusHandle,
}

impl Focusable for ThemeEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ThemeEditor {
    pub(crate) const fn family_id(&self) -> u64 {
        self.family_id
    }

    pub(crate) fn family_name(&self, cx: &App) -> String {
        cx.global::<ThemeLibrary>()
            .family(self.family_id)
            .map_or_else(|| "Theme".into(), |family| family.name().into())
    }

    pub(crate) fn try_new(
        family_id: u64,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let family = cx
            .global::<ThemeLibrary>()
            .family(family_id)
            .ok_or_else(|| anyhow::anyhow!("Theme family no longer exists"))?;
        let variant = family
            .variants()
            .first()
            .ok_or_else(|| anyhow::anyhow!("Theme family has no variants"))?;
        let edited = variant.id();
        let document = variant.document().clone();
        let editor = cx.new(|cx: &mut Context<Self>| {
            let color_query =
                cx.new(|cx| InputState::new(window, cx).placeholder("Search colors…"));
            let query_subscription = cx.subscribe(&color_query, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.refresh_color_list(cx);
                    cx.notify();
                }
            });
            let color_group: Entity<Choices> = make_choices(
                group_choices(Category::Colors),
                &Category::Colors.all_groups().into(),
                window,
                cx,
            );
            let group_subscription = cx.subscribe(&color_group, |this, _, event, cx| {
                if matches!(event, SelectEvent::Confirm(_)) {
                    this.refresh_color_list(cx);
                    cx.notify();
                }
            });
            let mut this = Self {
                family_id,
                edited,
                controls: Self::variant_controls(edited, &document, window, cx),
                category: Category::Colors,
                show_preview: false,
                active_color: None,
                preview: None,
                variant_miniatures: BTreeMap::new(),
                preview_pane: cx.new(|cx| super::preview::ThemePreview::new(window, cx)),
                regions: None,
                scroll: ScrollHandle::default(),
                color_list: ListState::new(0, ListAlignment::Top, gpui_kit::px(0.)),
                roles_list: ListState::new(roles::ROLE_ITEMS, ListAlignment::Top, gpui_kit::px(0.)),
                property_rows: Vec::new(),
                color_query,
                color_group,
                color_origins: ColorOriginFilters::default(),
                _group_subscription: group_subscription,
                rem_size: window.rem_size(),
                _query_subscription: query_subscription,
                error: None,
                rename: None,
                focus: cx.focus_handle(),
            };
            this.refresh_variant_appearances(cx);
            this.refresh_preview(cx);
            this.refresh_color_list(cx);
            this
        });
        editor.update(cx, |editor, cx| {
            editor.regions = Some(regions::EditorRegions::new(&cx.entity(), cx));
        });
        Ok(editor)
    }

    /// Below this width the variants move above the controls and the
    /// preview moves behind a toggle.
    fn is_narrow(window: &Window) -> bool {
        window.viewport_size().width.as_f32() < window.rem_size().as_f32() * 80.
    }

    pub(crate) fn select(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_rename(window, cx);
        if self.edited == id {
            return;
        }
        let Some(variant) = cx
            .global::<ThemeLibrary>()
            .family(self.family_id)
            .and_then(|family| family.variants().iter().find(|variant| variant.id() == id))
        else {
            return;
        };
        let document = variant.document().clone();
        self.apply_variant(id, &document, window, cx);
    }

    fn apply_variant(
        &mut self,
        id: u64,
        document: &ThemeDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let controls = Self::variant_controls(id, document, window, cx);
        let changed = self.edited != id;
        self.active_color = None;
        self.controls = controls;
        self.edited = id;
        self.refresh_preview(cx);
        self.refresh_color_list(cx);
        self.roles_list.remeasure();
        if changed {
            self.reset_property_scroll();
        }
        cx.notify();
    }

    fn set_category(&mut self, category: Category, window: &mut Window, cx: &mut Context<Self>) {
        if self.category == category {
            return;
        }
        self.category = category;
        self.color_group.update(cx, |group, cx| {
            group.set_items(SearchableVec::new(group_choices(category)), window, cx);
        });
        self.reset_color_filters(window, cx);
        self.reset_property_scroll();
        cx.notify();
    }

    fn reset_color_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all_groups = self.category.all_groups();
        self.color_group.update(cx, |group, cx| {
            group.set_selected_value(&all_groups.into(), window, cx);
        });
        self.color_query
            .update(cx, |query, cx| query.set_value("", window, cx));
        self.color_origins = ColorOriginFilters::default();
        self.refresh_color_list(cx);
    }

    fn refresh_preview(&mut self, cx: &mut App) {
        self.preview = cx
            .global::<ThemeLibrary>()
            .resolved(self.edited, cx.global::<FontCatalog>())
            .ok()
            .map(Rc::new);
        if let Some(appearance) = self.preview.clone() {
            self.set_miniature(self.edited, appearance, cx);
        }
        self.preview_pane
            .update(cx, |pane, cx| pane.set_appearance(self.preview.clone(), cx));
    }

    /// Resolve every variant of the family, dropping removed ones.
    fn refresh_variant_appearances(&mut self, cx: &mut App) {
        let library = cx.global::<ThemeLibrary>();
        let catalog = cx.global::<FontCatalog>();
        let appearances: Vec<_> = library.family(self.family_id).map_or_default(|family| {
            family
                .variants()
                .iter()
                .filter_map(|variant| {
                    let id = variant.id();
                    library
                        .resolved(id, catalog)
                        .ok()
                        .map(|appearance| (id, Rc::new(appearance)))
                })
                .collect()
        });
        self.variant_miniatures
            .retain(|id, _| appearances.iter().any(|(variant, _)| variant == id));
        for (id, appearance) in appearances {
            self.set_miniature(id, appearance, cx);
        }
    }

    fn set_miniature(&mut self, id: u64, appearance: Rc<ResolvedAppearance>, cx: &mut App) {
        if let Some(miniature) = self.variant_miniatures.get(&id) {
            miniature.update(cx, |miniature, cx| miniature.set_appearance(appearance, cx));
        } else {
            self.variant_miniatures
                .insert(id, cx.new(|_| variants::VariantMiniature::new(appearance)));
        }
    }

    fn variant_controls(
        id: u64,
        document: &ThemeDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> VariantControls {
        let library = cx.global::<ThemeLibrary>();
        let resolved = library.resolved(id, cx.global::<FontCatalog>()).ok();
        let mut colors = document.colors().unwrap_or_default();
        colors.extend(themes::highlight_tokens(
            &document.config().highlight.clone().unwrap_or_default(),
        ));
        let mut font_control = |role| {
            let value = document.font(role).map(SharedString::from);
            make_choices(fonts::font_choices(document, role, cx), &value, window, cx)
        };
        let fonts = FontControls {
            interface: font_control(FontRole::Interface),
            reading: font_control(FontRole::Reading),
            headings: font_control(FontRole::Headings),
            code: font_control(FontRole::Code),
        };
        let mut rows = BTreeMap::new();
        for (token, valid) in colors {
            let display = valid
                .clone()
                .or_else(|| {
                    resolved
                        .as_ref()
                        .and_then(|appearance| color_editing::resolved_color(appearance, &token))
                })
                .unwrap_or_default();
            rows.insert(
                token,
                ColorRow {
                    controls: None,
                    valid,
                    display,
                },
            );
        }
        let mut subscriptions = Vec::new();
        for (role, state) in fonts.iter() {
            subscriptions.push(cx.subscribe_in(
                state,
                window,
                move |this, _, event, window, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event
                        && this.edited == id
                    {
                        let value = value.as_ref().map(ToString::to_string);
                        let result = cx.global_mut::<ThemeLibrary>().update_font(id, role, value);
                        this.handle_change(result, id, cx);
                        this.refresh_font_choices(id, window, cx);
                    }
                },
            ));
        }
        VariantControls {
            fonts,
            colors: rows,
            _subscriptions: subscriptions,
        }
    }

    fn handle_change(&mut self, result: anyhow::Result<u64>, id: u64, cx: &mut Context<Self>) {
        match result {
            Ok(family_id) => {
                self.error = None;
                self.refresh_preview(cx);
                let name = cx
                    .global::<ThemeLibrary>()
                    .variant_by_id(id)
                    .map(|v| v.name().to_owned());
                if name.is_some_and(|name| {
                    crate::app::settings::ThemeKind::ALL
                        .into_iter()
                        .any(|kind| cx.global::<ThemeLibrary>().current(kind) == name)
                }) {
                    themes::refresh_current(cx);
                }
                ThemeLibrary::schedule_save(family_id, cx);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn reset_property_scroll(&self) {
        self.color_list.scroll_to(gpui_kit::ListOffset::default());
        self.roles_list.scroll_to(gpui_kit::ListOffset::default());
        self.scroll
            .set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)));
    }
}

fn make_choices<T: Clone + PartialEq + 'static>(
    items: Vec<Choice<T>>,
    selected: &T,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Choices<T>> {
    let ix = items
        .iter()
        .position(|choice| &choice.value == selected)
        .unwrap_or(0);
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(items),
            Some(IndexPath::default().row(ix)),
            window,
            cx,
        )
        .searchable(true)
    })
}

fn group_choices(category: Category) -> Vec<Choice> {
    category
        .groups()
        .iter()
        .map(|group| Choice::new(*group, *group))
        .collect()
}
