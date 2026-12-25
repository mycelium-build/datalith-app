//! Layout and interaction geometry shared by native and GPUI Base views.
pub mod camera;
pub mod model;
pub mod physics;
pub mod snapshot;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[must_use]
pub const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}
#[cfg(test)]
mod desktop_parity {
    use super::{
        camera::Camera,
        model::{GraphSnapshot, label_node_indices},
        physics::Simulation,
        point, snapshot,
    };
    use std::path::Path;
    // Values captured from the GPUI renderer before extraction.
    fn positions(graph: &GraphSnapshot, expected: &[(f32, f32)]) {
        assert_eq!(graph.nodes.len(), expected.len());
        for (node, (x, y)) in graph.nodes.iter().zip(expected) {
            assert!((node.position.x - x).abs() < 0.002 && (node.position.y - y).abs() < 0.002);
        }
    }

    #[test]
    #[allow(clippy::unreadable_literal, clippy::too_many_lines)]
    fn overview_graph_matches_desktop() {
        let definition = crate::VaultCatalog::parse_base(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/vault/Overview.base"
        )))
        .unwrap();
        let mut config = definition
            .views
            .iter()
            .find_map(|v| v.as_graph())
            .unwrap()
            .clone();
        for show in [true, false] {
            config.display.orphan.show = show;
            let rows = [
                (
                    "Welcome.md",
                    vec!["B.md", "B.md", "Welcome.md", "No.md"],
                    vec![true, true],
                ),
                ("B.md", vec!["Welcome.md", "dir/Café.md"], vec![false, true]),
                ("dir/Café.md", vec![], vec![]),
                ("Orphan.md", vec![], vec![true]),
            ]
            .map(|(p, links, hits)| {
                (
                    p.into(),
                    links.into_iter().map(String::from).collect(),
                    hits,
                )
            });
            let mut graph =
                snapshot::build(&config, Path::new("root"), rows, vec!["Count: 4".into()]);
            let viewport = point(360., 720.);
            let mut camera = Camera::default();
            camera.fit(&graph.nodes, viewport);
            let mut sim = Simulation::default();
            positions(
                &graph,
                if show {
                    &[
                        (85.63318, 217.0097),
                        (-75.39829, 86.736496),
                        (152.0113, -115.911736),
                        (-183.3323, 88.732216),
                    ]
                } else {
                    &[
                        (85.63318, 217.0097),
                        (-75.39829, 86.736496),
                        (152.0113, -115.911736),
                    ]
                },
            );
            let (zoom, x, y) = if show {
                (0.85657644, 12.464444, -43.69854)
            } else {
                (1.2341266, -47.275074, -62.95939)
            };
            assert!(
                (camera.zoom - zoom).abs() < 0.00001
                    && (camera.pan.x - x).abs() < 0.001
                    && (camera.pan.y - y).abs() < 0.001
            );
            for (node, r) in graph.nodes.iter().zip([7.1507816, 6.218071, 6.218071, 4.0]) {
                assert!((node.radius - r).abs() < 0.00001);
            }
            assert_eq!(
                graph
                    .legend
                    .iter()
                    .map(|e| e.name.as_str())
                    .collect::<Vec<_>>(),
                ["Welcome", "Guides", "References", "Formats"]
            );
            let expected = [
                (0.92063016, 0.5328371, 0.23012906),
                (0.29458252, 0.6394614, 0.96974903),
                (0.1389102, 0.72969997, 0.49172276),
                (0.7801856, 0.4904735, 0.846178),
            ];
            for (item, (r, g, b)) in graph.legend.iter().zip(expected) {
                let c = item.color.unwrap();
                assert!(
                    (c.red - r).abs()
                        + (c.green - g).abs()
                        + (c.blue - b).abs()
                        + (c.alpha - 1.).abs()
                        < 0.00001
                );
            }
            assert_eq!(
                graph
                    .edges
                    .iter()
                    .map(|e| (e.source, e.target, e.reciprocal))
                    .collect::<Vec<_>>(),
                [(0, 1, true), (1, 0, true), (1, 2, false)]
            );
            let center = point(180., 360.);
            camera.zoom_at(2.5, center, viewport);
            assert_eq!(
                label_node_indices(&graph.nodes, camera, viewport, None),
                if show { vec![1] } else { vec![] }
            );
            for i in 0..16 {
                sim.step(&mut graph, (i < 4).then_some(1));
            }
            positions(
                &graph,
                if show {
                    &[
                        (46.869152, 172.4922),
                        (-40.733612, 73.96712),
                        (81.05911, -51.540546),
                        (-176.79657, 84.43959),
                    ]
                } else {
                    &[
                        (46.492874, 172.43216),
                        (-41.828876, 74.028725),
                        (80.85116, -51.498055),
                    ]
                },
            );
            let mut steps = 16;
            while !sim.is_sleeping() && steps < 2000 {
                sim.step(&mut graph, None);
                steps += 1;
            }
            positions(
                &graph,
                if show {
                    &[
                        (46.571587, 84.83954),
                        (-39.881577, -5.2112164),
                        (73.886765, -52.109226),
                        (-113.1292, 48.479965),
                    ]
                } else {
                    &[
                        (43.051067, 78.389305),
                        (-59.052464, 6.5267735),
                        (55.83643, -43.22464),
                    ]
                },
            );
            assert_eq!(steps, 1551);
        }
    }
}
