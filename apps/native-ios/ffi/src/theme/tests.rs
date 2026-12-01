use super::*;
use anyhow::{Context as _, ensure};

fn parse(source: &str) -> Result<ParsedThemeFamily, ThemeImportError> {
    parse_theme_family(source.as_bytes(), &[], &[])
}

#[test]
fn repairs_independent_properties_and_legacy_fonts() -> anyhow::Result<()> {
    let family = parse(
        r##"{"name":" Solar ","themes":[
        {"name":"Unrelated","mode":"DARK","colors":{"background":"#abc8","border":"bogus","link":"red-500/50"},
         "font.family":" Georgia ","mono_font.family":" Courier ","fonts":{"interface":" ","code":" Menlo "},
         "highlight":{"syntax":{"comment":{"color":"#abcd"},"keyword":false,"string":{"color":"#fff","font_weight":42}}}},
        {"mode":"dark"}]}"##,
    )?;
    let first = family.variants.first().context("missing light variant")?;
    ensure!(family.name == "Solar");
    ensure!(first.name == "Solar Variant 1");
    ensure!(!first.dark);
    ensure!(first.colors.get("background") == Some(&0xaabb_cc88));
    ensure!(first.colors.get("link") == Some(&0xef44_4480));
    ensure!(first.colors.get("highlight:syntax.comment") == Some(&0xaabb_ccdd));
    ensure!(!first.colors.contains_key("border"));
    ensure!(!first.colors.contains_key("highlight:syntax.string"));
    ensure!(first.fonts.get("interface").map(String::as_str) == Some("Georgia"));
    ensure!(first.fonts.get("code").map(String::as_str) == Some("Menlo"));
    ensure!(
        family
            .variants
            .get(1)
            .context("missing second variant")?
            .dark
    );
    ensure!(
        parse("null")?
            .variants
            .first()
            .context("missing repaired variant")?
            .name
            == "Untitled theme"
    );
    ensure!(parse("{").is_err());
    ensure!(parse(r#"{"themes":[],}"#).is_err());
    Ok(())
}

#[test]
fn imports_copy_names_and_reject_variant_collisions() -> anyhow::Result<()> {
    let data =
        br#"{"name":"Field","themes":[{"name":"Field Day"},{"name":"Field Night","mode":"dark"}]}"#;
    let copied = parse_theme_family(data, &["field".into(), "Field - Copy".into()], &[])?;
    ensure!(copied.name == "Field - Copy 2");
    ensure!(
        copied
            .variants
            .get(1)
            .context("missing copied variant")?
            .name
            == "Field - Copy 2 Night"
    );
    ensure!(parse_theme_family(data, &[], &["field day".into()]).is_err());
    ensure!(parse(r#"{"themes":[{"name":"Duplicate "},{"name":"duplicate"}]}"#).is_err());
    Ok(())
}

#[test]
fn all_bundled_themes_have_distinct_usable_variants() -> anyhow::Result<()> {
    let mut families = vec![];
    let mut variants = vec![];
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/themes");
    for entry in path.read_dir()? {
        let file = entry?.path();
        if file.extension().is_none_or(|s| s != "json") {
            continue;
        }
        let bytes = std::fs::read(file)?;
        let parsed = parse_theme_family(&bytes, &families, &variants)?;
        families.push(parsed.name);
        for variant in parsed.variants {
            ensure!(variant.colors.contains_key("background"));
            variants.push(variant.name);
        }
    }
    ensure!(variants.iter().any(|name| name == "Datalith Dark"));
    Ok(())
}
