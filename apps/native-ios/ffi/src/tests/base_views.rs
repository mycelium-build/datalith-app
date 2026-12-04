use super::{copy_dir, *};

fn docs() -> Result<(tempfile::TempDir, Arc<Vault>)> {
    let temp = tempfile::tempdir()?;
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault"),
        temp.path(),
    )?;
    let path = temp.path().to_str().context("temp path")?;
    let vault = Vault::open(path, path)?;
    Ok((temp, vault))
}

#[test]
fn graph_simulation_is_deterministic_cools_and_fits() -> Result<()> {
    let (_temp, vault) = docs()?;
    let base = vault.open_base("Overview.base".into())?;
    let graph = base.graph("Wiki")?;
    let sim = graph.simulation(42);
    let other = graph.simulation(42);
    ensure!(sim.positions() != graph.simulation(43).positions());
    for _ in 0..60 {
        sim.step(1.0 / 60.0);
        other.step(1.0 / 120.0);
        other.step(1.0 / 120.0);
    }
    ensure!(sim.positions() == other.positions());
    let first = *sim.positions().first().context("first point")?;
    ensure!(sim.hit_test(first) == Some(0));
    let focus = sim.focus(0);
    ensure!(!focus.incident_edges.is_empty());
    let viewport = GraphPoint { x: 520.0, y: 380.0 };
    let labels = sim.label_nodes(GraphCamera::default(), viewport, Some(0));
    ensure!(
        labels.contains(&0)
            && labels.len()
                == focus
                    .included_nodes
                    .iter()
                    .filter(|included| **included)
                    .count()
    );
    ensure!(
        sim.label_nodes(GraphCamera::default(), viewport, None)
            .is_empty()
    );
    let pinned = GraphPoint { x: 200.0, y: -70.0 };
    sim.pin(Some(0));
    sim.drag(pinned);
    for _ in 0..120 {
        sim.step(0.25);
    }
    ensure!(sim.positions().first() == Some(&pinned));
    ensure!(!sim.step(0.25));
    let settled = sim.positions();
    sim.step(0.25);
    ensure!(sim.positions() == settled);
    sim.pin(None);
    sim.reheat();
    ensure!(sim.step(1.0 / 60.0));
    ensure!(sim.positions().first() != Some(&pinned));
    let viewport = GraphPoint { x: 520.0, y: 380.0 };
    let camera = sim.fit(viewport);
    ensure!((0.1..=1.5).contains(&camera.zoom));
    for (point, node) in sim.positions().iter().zip(graph.data().nodes) {
        let x = point
            .x
            .mul_add(camera.zoom, viewport.x / 2.0 + camera.pan.x);
        let y = point
            .y
            .mul_add(camera.zoom, viewport.y / 2.0 + camera.pan.y);
        let radius = node.radius * camera.zoom;
        ensure!(x - radius >= 31.99 && x + radius <= viewport.x - 31.99);
        ensure!(y - radius >= 31.99 && y + radius <= viewport.y - 31.99);
    }
    Ok(())
}
