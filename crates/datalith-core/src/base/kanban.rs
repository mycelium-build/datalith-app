//! Kanban view configuration.

use anyhow::{Result, bail};

use crate::base::{BaseDefinition, BaseView, CardImageFit, DisplayProperty, GroupRule, ViewKind};
use crate::expr::{CmpOp, Expr, FileField, LogicOp, PropertyRef};
use crate::filter::Filter;

/// The particular settings of a `type: kanban` view.
///
/// `group` is non-optional:
/// columns are the values of the grouped property,
/// so a Kanban view without a group cannot be constructed.
#[derive(Clone, Debug, PartialEq)]
pub struct KanbanConfig {
    pub group: GroupRule,
    pub image: Option<DisplayProperty>,
    pub image_fit: CardImageFit,
    pub image_aspect_ratio: f32,
    pub column_width: f32,
}

pub fn build(
    group: GroupRule,
    image: Option<String>,
    image_fit: Option<CardImageFit>,
    image_aspect_ratio: Option<f32>,
    column_width: Option<f32>,
) -> Result<ViewKind> {
    let image = image
        .map(|source| super::parse::display_property(&source))
        .transpose()?;
    let image_aspect_ratio = image_aspect_ratio.unwrap_or(1.0);
    if !image_aspect_ratio.is_finite() || image_aspect_ratio <= 0.0 {
        bail!("view.imageAspectRatio must be greater than 0");
    }
    let column_width = column_width.unwrap_or(260.0);
    if !column_width.is_finite() || column_width <= 0.0 {
        bail!("view.columnWidth must be greater than 0");
    }
    Ok(ViewKind::Kanban(KanbanConfig {
        group,
        image,
        image_fit: image_fit.unwrap_or_default(),
        image_aspect_ratio,
        column_width,
    }))
}

impl BaseDefinition {
    /// The one positive folder constraint shared by the Base and the selected view.
    /// A folder column, when present, supplies its own destination instead.
    #[must_use]
    pub fn card_folder<'a>(&'a self, view: &'a BaseView) -> Option<&'a str> {
        let mut folder = None;
        if collect(&self.filters, &mut folder, true) && collect(&view.filters, &mut folder, true) {
            folder
        } else {
            None
        }
    }
}

// Only direct conjuncts can choose a destination. An unrelated OR or NOT is harmless.
fn collect<'a>(filter: &'a Filter, folder: &mut Option<&'a str>, required: bool) -> bool {
    match filter {
        Filter::MatchAll => true,
        Filter::Expression(e) => inspect(&e.expr, folder, required),
        Filter::And(parts) => parts.iter().all(|part| collect(part, folder, required)),
        Filter::Or(parts) => parts.iter().all(|part| collect(part, folder, false)),
        Filter::Not(part) => collect(part, folder, false),
    }
}

fn inspect<'a>(expr: &'a Expr, folder: &mut Option<&'a str>, required: bool) -> bool {
    const FIELD: Expr = Expr::Property(PropertyRef::File(FileField::Folder));
    let candidate = match expr {
        Expr::Call(name, args) if name == "file.inFolder" => {
            let [Expr::Text(path)] = args.as_slice() else {
                return false;
            };
            path
        }
        Expr::Compare {
            op: CmpOp::Equal,
            left,
            right,
        } if **left == FIELD || **right == FIELD => {
            let other = if **left == FIELD { right } else { left };
            let Expr::Text(path) = other.as_ref() else {
                return false;
            };
            path
        }
        Expr::Logic {
            op: LogicOp::And,
            left,
            right,
        } => {
            return inspect(left, folder, required) && inspect(right, folder, required);
        }
        Expr::Logic { left, right, .. }
        | Expr::Compare { left, right, .. }
        | Expr::Arithmetic { left, right, .. } => {
            return inspect(left, folder, false) && inspect(right, folder, false);
        }
        Expr::Not(inner) | Expr::Neg(inner) => return inspect(inner, folder, false),
        Expr::Method { subject, args, .. } => {
            return inspect(subject, folder, false)
                && args.iter().all(|arg| inspect(arg, folder, false));
        }
        Expr::Call(_, args) => return args.iter().all(|arg| inspect(arg, folder, false)),
        _ => return *expr != FIELD,
    };
    let path = candidate.trim_matches('/');
    if !required
        || folder.is_some()
        || path.contains(['\\', ':'])
        || path.contains(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.'))
    {
        return false;
    }
    *folder = Some(path);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn destination(global: &str, local: &str) -> Option<String> {
        let base = BaseDefinition::parse(&format!(
            "filters: {global}\nviews:\n  - type: kanban\n    name: Board\n    groupBy: {{property: status}}\n    filters: {local}"
        )).unwrap();
        base.card_folder(base.views.first().unwrap())
            .map(str::to_owned)
    }

    #[test]
    fn card_folder_uses_only_required_literals() {
        for (global, local) in [
            (r#"file.inFolder("/Mes projets/Été/")"#, "status != null"),
            ("null", r#"file.folder == "Mes projets/Été""#),
            (r#"'"Mes projets/Été" == file.folder'"#, "null"),
            (
                r#"{and: ['file.inFolder("Mes projets/Été")', '!title.startsWith("Draft")']}"#,
                "{or: [active, urgent]}",
            ),
            ("null", r#"active && file.inFolder("Mes projets/Été")"#),
        ] {
            assert_eq!(
                destination(global, local).as_deref(),
                Some("Mes projets/Été")
            );
        }
    }

    #[test]
    fn card_folder_rejects_ambiguous_and_unsafe_filters() {
        let books = r#"file.inFolder("Books")"#;
        for (global, local) in [
            ("null", "null"),
            (books, books),
            (books, r#"file.folder == "Other""#),
            (books, r#"{not: 'file.inFolder("Books/Old")'}"#),
            ("null", r#"{or: ['file.inFolder("Books")', active]}"#),
            ("null", r#"file.inFolder("Books") || active"#),
            ("null", r#"'!file.inFolder("Books")'"#),
            ("null", r#"file.folder != "Books""#),
            ("null", "file.folder == folder"),
        ] {
            assert_eq!(destination(global, local), None);
        }
        for bad in [
            "",
            "/",
            "../out",
            "a/../b",
            "a//b",
            ".hidden",
            "a/.private",
            "C:/bad",
            r"a\\b",
        ] {
            assert_eq!(
                destination(&format!(r#"file.inFolder("{bad}")"#), "null"),
                None,
                "{bad}"
            );
        }
    }
}
