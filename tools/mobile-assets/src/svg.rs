//! The two SVG shapes of `assets/`: 7×7 icons written by `scripts/txt2svg.py` and the 32×32 logo
//! written by `scripts/app_icon.py`. Both are a list of 1×1 `<rect>` cells, which is all this reads.

use std::collections::BTreeMap;

use crate::Result;

/// One painted cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub x: u32,
    pub y: u32,
    /// `#rrggbb`, or `None` for `currentColor` (the icons).
    pub fill: Option<String>,
    /// `None` when opaque.
    pub opacity: Option<String>,
}

/// A pixel-art SVG: its square grid size and its cells.
#[derive(Debug)]
pub struct PixelArt {
    pub size: u32,
    pub cells: Vec<Cell>,
}

/// A paint: fill (`None` for `currentColor`) and opacity (`None` when opaque).
pub type Paint = (Option<String>, Option<String>);

/// A horizontal run of cells: `(x, y, length)`.
pub type Run = (u32, u32, u32);

/// Reads a pixel-art SVG, refusing anything that is not a square grid of 1×1 cells.
pub fn parse(name: &str, text: &str) -> Result<PixelArt> {
    let size = view_box(name, text)?;
    let mut cells: Vec<Cell> = Vec::new();
    for piece in text.split("<rect").skip(1) {
        let Some((attributes, _)) = piece.split_once("/>") else {
            return Err(format!("{name}: unterminated <rect>"));
        };
        let attributes = attributes_of(name, attributes)?;
        let number = |key: &str| -> Result<u32> {
            attributes
                .get(key)
                .ok_or_else(|| format!("{name}: <rect> without {key}"))?
                .parse()
                .map_err(|_| format!("{name}: <rect> with a bad {key}"))
        };
        if number("width")? != 1 || number("height")? != 1 {
            return Err(format!("{name}: only 1×1 cells are supported"));
        }
        let cell = Cell {
            x: number("x")?,
            y: number("y")?,
            fill: attributes.get("fill").cloned(),
            opacity: attributes.get("opacity").cloned(),
        };
        if cell.x >= size || cell.y >= size {
            return Err(format!(
                "{name}: cell {},{} is outside the grid",
                cell.x, cell.y
            ));
        }
        if let Some(fill) = &cell.fill
            && !is_hex_colour(fill)
        {
            return Err(format!("{name}: fill {fill} is not #rrggbb"));
        }
        if let Some(opacity) = &cell.opacity
            && !opacity
                .parse::<f64>()
                .is_ok_and(|value| value > 0.0 && value < 1.0)
        {
            return Err(format!("{name}: opacity {opacity} is not between 0 and 1"));
        }
        if cells
            .iter()
            .any(|other| other.x == cell.x && other.y == cell.y)
        {
            return Err(format!(
                "{name}: cell {},{} is painted twice",
                cell.x, cell.y
            ));
        }
        cells.push(cell);
    }
    // `<svg>`, `</svg>` and the cells: nothing else may be drawn.
    if text.matches('<').count() != cells.len().saturating_add(2) {
        return Err(format!("{name}: holds elements other than <rect> cells"));
    }
    Ok(PixelArt { size, cells })
}

fn view_box(name: &str, text: &str) -> Result<u32> {
    let value = text
        .split_once("viewBox=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(value, _)| value)
        .ok_or_else(|| format!("{name}: no viewBox"))?;
    let numbers: Vec<&str> = value.split_whitespace().collect();
    match numbers.as_slice() {
        ["0", "0", width, height] if width == height => width
            .parse()
            .map_err(|_| format!("{name}: bad viewBox {value}")),
        _ => Err(format!("{name}: viewBox {value} is not a square from 0 0")),
    }
}

fn attributes_of(name: &str, text: &str) -> Result<BTreeMap<String, String>> {
    let bad = || format!("{name}: bad attribute in <rect{text}/>");
    let pieces: Vec<&str> = text.split('"').collect();
    let (pairs, rest) = pieces.as_chunks::<2>();
    let mut attributes = BTreeMap::new();
    for [key, value] in pairs {
        let key = key.trim().strip_suffix('=').ok_or_else(bad)?;
        attributes.insert(key.to_owned(), (*value).to_owned());
    }
    if rest.iter().any(|rest| !rest.trim().is_empty()) {
        return Err(bad());
    }
    Ok(attributes)
}

fn is_hex_colour(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|hex| hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The cells of `art` grouped by paint, each group as horizontal runs sorted by row then column.
pub fn runs(art: &PixelArt) -> BTreeMap<Paint, Vec<Run>> {
    let mut groups: BTreeMap<Paint, Vec<(u32, u32)>> = BTreeMap::new();
    for cell in &art.cells {
        groups
            .entry((cell.fill.clone(), cell.opacity.clone()))
            .or_default()
            .push((cell.y, cell.x));
    }
    groups
        .into_iter()
        .map(|(paint, mut cells)| {
            cells.sort_unstable();
            let mut runs: Vec<Run> = Vec::new();
            for (y, x) in cells {
                match runs.last_mut() {
                    Some((run_x, run_y, length))
                        if *run_y == y && run_x.checked_add(*length) == Some(x) =>
                    {
                        *length = length.saturating_add(1);
                    }
                    _ => runs.push((x, y, 1)),
                }
            }
            (paint, runs)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails by panicking")]

    use super::{parse, runs};

    #[test]
    fn reads_cells_and_merges_runs() {
        let art = parse(
            "t",
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="7" height="7" viewBox="0 0 7 7" fill="currentColor"><rect x="1" y="0" width="1" height="1"/><rect x="2" y="0" width="1" height="1"/><rect x="4" y="0" width="1" height="1"/><rect x="0" y="6" width="1" height="1" opacity="0.25"/></svg>"#,
        )
        .unwrap();
        assert_eq!(art.size, 7);
        let runs = runs(&art);
        assert_eq!(runs.get(&(None, None)).unwrap(), &[(1, 0, 2), (4, 0, 1)]);
        assert_eq!(
            runs.get(&(None, Some("0.25".to_owned()))).unwrap(),
            &[(0, 6, 1)]
        );
    }

    #[test]
    fn refuses_other_shapes() {
        for svg in [
            r#"<svg viewBox="0 0 7 7"><rect x="7" y="0" width="1" height="1"/></svg>"#,
            r#"<svg viewBox="0 0 7 7"><rect x="0" y="0" width="2" height="1"/></svg>"#,
            r#"<svg viewBox="0 0 7 7"><circle r="1"/></svg>"#,
            r#"<svg viewBox="0 0 7 8"></svg>"#,
        ] {
            assert!(parse("t", svg).is_err(), "{svg}");
        }
    }
}
