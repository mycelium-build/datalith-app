use super::cards;
pub(super) use base::{
    BaseItem, BaseRow, BaseSnapshot, SummaryDisplay, file_name, path_text, summary_entry_text,
    summary_inline_line,
};
use datalith_core::base::{BaseDefinition, ViewType};
use datalith_vault::{VaultCatalog, base};
use std::collections::BTreeMap;

pub(super) enum BaseStatus {
    Loading,
    Empty(BaseSnapshot),
    Ready(BaseSnapshot),
    Error(String),
}

pub(super) async fn load_snapshot(
    definition: BaseDefinition,
    selected_name: Option<&str>,
    catalog: VaultCatalog,
) -> anyhow::Result<BaseSnapshot> {
    let mut snapshot = base::load_snapshot(definition, selected_name, &catalog).await?;
    let view = snapshot
        .definition
        .views
        .get(snapshot.view_index)
        .ok_or_else(|| anyhow::anyhow!("Base view is missing"))?;
    let root = catalog.root();
    let image_property = view
        .as_cards()
        .and_then(|cards| cards.image.as_ref())
        .or_else(|| view.as_kanban().and_then(|kanban| kanban.image.as_ref()));
    if matches!(view.view_type, ViewType::Cards | ViewType::Kanban)
        && let Some(image) = image_property
    {
        let pending = cards::collect_card_image_targets(
            &image.source,
            &snapshot.rows,
            &snapshot.projection_index,
        );
        let resolved = if pending.is_empty() {
            BTreeMap::new()
        } else {
            catalog.resolve_paths(pending)
        };
        for row in &mut snapshot.rows {
            row.image = cards::resolve_card_image(
                &image.source,
                row,
                &snapshot.projection_index,
                &root,
                &resolved,
            );
        }
    }

    Ok(snapshot)
}
