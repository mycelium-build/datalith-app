use std::collections::BTreeMap;

use datalith_core::base::SortDirection;
use datalith_core::expr::Expr;
use datalith_core::filter::Filter;

use super::super::test_support::{catalog_with, expression};
use crate::catalog::BaseQuery;

fn source(text: &str) -> String {
    text.to_string()
}

#[test]
fn desktop_creation_dates_keep_the_filesystem_clock_and_unix_epoch() {
    pollster::block_on(async {
        let (database, root) = catalog_with(&[("Dates/Creation.md", "file creation time")]).await;
        let connection = database.connection().await.unwrap();
        for epoch in [false, true] {
            if epoch {
                connection
                    .execute("UPDATE documents SET created_ns = 0", ())
                    .await
                    .unwrap();
            }
            let expected = connection
                .query(
                    "SELECT datetime(created_ns / 1000000000, 'unixepoch') FROM documents",
                    (),
                )
                .await
                .unwrap()
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap();
            let query = BaseQuery {
                filters: Filter::MatchAll,
                formulas: BTreeMap::new(),
                projections: vec![source("file.ctime")],
                sort: vec![(source("file.ctime"), SortDirection::Asc)],
                group_by: None,
                summaries: Vec::new(),
                classes: Vec::new(),
                limit: None,
            };
            let selection = database.query_base(query).await.unwrap();
            let row = selection.documents.first().unwrap();
            assert_eq!(row.values.first().unwrap(), &expected);
        }
        let _ = std::fs::remove_dir_all(root);
    });
}

#[test]
fn file_predicates_compile_and_match() {
    pollster::block_on(async {
        let (database, root) = catalog_with(&[
            (
                "Notes/A.md",
                "---\ntags: [front]\nprefix: A\nsuffix: A\n---\n[[Welcome]]",
            ),
            ("Other/B.md", "---\n---\nplain"),
            ("Welcome.md", "---\n---\n"),
        ])
        .await;
        for (filter_source, expected) in [
            ("file.name.startsWith(prefix)", 1usize),
            ("file.name.endsWith(suffix)", 1),
            ("file.name.startsWith(file.name)", 3),
            ("file.name.startsWith(\"A\")", 1),
            ("file.name.endsWith(\"*\")", 0),
            ("file.hasTag(\"front\")", 1),
            ("file.hasTag(\"missing-tag\")", 0),
            ("file.hasLink(\"Welcome\")", 1),
            ("file.hasLink(\"Welcome.md\")", 1),
            ("file.inFolder(\"Notes\")", 1),
            ("file.inFolder(\"Missing\")", 0),
        ] {
            let query = BaseQuery {
                filters: expression(filter_source),
                formulas: BTreeMap::new(),
                projections: vec![source("file.name")],
                sort: vec![],
                group_by: None,
                summaries: Vec::new(),
                classes: Vec::new(),
                limit: None,
            };
            let selection = database
                .query_base(query)
                .await
                .unwrap_or_else(|error| panic!("test setup: {filter_source}: {error}"));
            assert_eq!(selection.total_matched, expected, "{filter_source}");
            if filter_source == r#"file.hasLink("Welcome")"# {
                assert_eq!(selection.documents[0].path, root.join("Notes/A.md"));
            }
        }
        drop(database);
        let _ = std::fs::remove_dir_all(root);
    });
}

#[test]
fn formulas_project_and_group_by_buckets_rows() {
    pollster::block_on(async {
        let (database, root) = catalog_with(&[
            ("A.md", "---\nprice: 4\ncount: 2\n---\n"),
            ("B.md", "---\nprice: 8\ncount: 2\n---\n"),
            ("C.md", "---\nprice: 1\ncount: 5\n---\n"),
        ])
        .await;
        let mut formulas = BTreeMap::new();
        formulas.insert("ppu".to_string(), Expr::parse("price / count").unwrap());
        let query = BaseQuery {
            filters: Filter::MatchAll,
            formulas,
            projections: vec![source("formula.ppu"), source("count")],
            sort: vec![],
            group_by: Some((source("count"), SortDirection::Asc)),
            summaries: vec![(
                source("formula.ppu"),
                crate::SummaryRef::Default(datalith_core::base::Summary::Average),
            )],
            limit: Some(50),
            classes: Vec::new(),
        };
        let selection = database.query_base(query).await.unwrap();
        assert_eq!(selection.total_matched, 3);
        let first = &selection.documents[0].values[0];
        assert_eq!(first.as_f64(), Some(2.0), "ppu for A is price/count=2");
        let last = selection.documents.last().unwrap();
        assert!(last.path.ends_with("C.md"));
        assert_eq!(last.values[0].as_f64(), Some(0.2));
        let whole_set = selection
            .summaries
            .iter()
            .find(|(key, _)| key.is_none())
            .expect("whole-set summary entry");
        let average = whole_set.1[0].as_f64().unwrap();
        assert!((average - 2.066_666_7).abs() < 1e-4, "{average}");
        drop(database);
        let _ = std::fs::remove_dir_all(root);
    });
}
