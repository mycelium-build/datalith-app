//! Card image resolution and rendering for the cards view.

use gpui_kit::component::ActiveTheme;
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, MouseButton, ObjectFit,
    ParentElement, SharedUri, Styled, div, img, prelude::StyledImage as _, px,
};

use crate::viewers::base::cards::CARD_RADIUS;
use datalith_core::base::{BaseView, CardImageFit};

use super::super::BaseViewState;
use super::CardImage;

pub(in crate::viewers::base) fn render_card_image(
    image: CardImage,
    card_width: f32,
    view: &BaseView,
    fullscreen_entity: Entity<BaseViewState>,
    cx: &App,
) -> AnyElement {
    let (image_fit, image_aspect_ratio) = view
        .as_cards()
        .map(|cards| (cards.image_fit, cards.image_aspect_ratio))
        .or_else(|| {
            view.as_kanban()
                .map(|kanban| (kanban.image_fit, kanban.image_aspect_ratio))
        })
        .unwrap_or((CardImageFit::Cover, 1.0));
    let image_height = card_width / image_aspect_ratio;
    let object_fit = match image_fit {
        CardImageFit::Cover => ObjectFit::Cover,
        CardImageFit::Contain => ObjectFit::Contain,
    };
    let mut container = div()
        .w_full()
        .h(px(image_height))
        .overflow_hidden()
        .rounded(px(CARD_RADIUS))
        .bg(cx.theme().background);
    let preview_image = image.clone();
    container =
        container
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                fullscreen_entity.update(cx, |state, cx| {
                    state.fullscreen_image = Some(preview_image.clone());
                    // Take the focus, so Escape reaches the viewer to close it.
                    state.focus_handle.focus(window, cx);
                    cx.notify();
                });
            });
    let image_element = match image {
        CardImage::Local(path) => img(crate::viewers::image::image_source(&path))
            .size_full()
            .object_fit(object_fit)
            .aspect_ratio(image_aspect_ratio)
            .rounded(px(CARD_RADIUS))
            .into_any_element(),
        CardImage::External(url) => img(SharedUri::from(url))
            .size_full()
            .object_fit(object_fit)
            .aspect_ratio(image_aspect_ratio)
            .rounded(px(CARD_RADIUS))
            .into_any_element(),
    };
    container.child(image_element).into_any_element()
}
