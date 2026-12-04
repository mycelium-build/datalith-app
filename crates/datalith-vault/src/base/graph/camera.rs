//! The graph camera: pan and zoom over world coordinates, as the desktop's Base graph draws them.
//!
//! `screen = viewport / 2 + pan + world * zoom`. Moved from
//! `crates/datalith-ui/src/viewers/base/graph/camera.rs`; mobile's `GraphSession` uses the same.

use super::model::ViewNode;
use super::{Point, point};

/// The camera's zoom limits.
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;
/// Fit never zooms in past this.
pub const FIT_MAX_ZOOM: f32 = 1.5;
/// Fit leaves this much of the viewport around the nodes, in total per axis.
pub const FIT_MARGIN: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphCamera {
    pub pan: Point,
    pub zoom: f32,
}

impl Default for GraphCamera {
    fn default() -> Self {
        Self {
            pan: Point::default(),
            zoom: 1.0,
        }
    }
}

impl GraphCamera {
    #[must_use]
    pub fn world_to_screen(&self, world: Point, viewport: Point) -> Point {
        point(
            world.x.mul_add(self.zoom, viewport.x / 2.0 + self.pan.x),
            world.y.mul_add(self.zoom, viewport.y / 2.0 + self.pan.y),
        )
    }

    #[must_use]
    pub fn screen_to_world(&self, screen: Point, viewport: Point) -> Point {
        point(
            (screen.x - viewport.x / 2.0 - self.pan.x) / self.zoom,
            (screen.y - viewport.y / 2.0 - self.pan.y) / self.zoom,
        )
    }

    /// Sets the zoom, clamped to the limits, keeping the world point under `pointer` in place.
    pub fn zoom_at(&mut self, zoom: f32, pointer: Point, viewport: Point) {
        let world = self.screen_to_world(pointer, viewport);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = point(
            world.x.mul_add(-self.zoom, pointer.x - viewport.x / 2.0),
            world.y.mul_add(-self.zoom, pointer.y - viewport.y / 2.0),
        );
    }

    /// Centres the nodes' bounds in the viewport, at most at [`FIT_MAX_ZOOM`]. No node: the
    /// default camera.
    pub fn fit(&mut self, nodes: &[ViewNode], viewport: Point) {
        self.fit_circles(
            nodes.iter().map(|node| (node.position, node.radius)),
            viewport,
        );
    }

    /// [`Self::fit`] over `(centre, radius)` circles.
    pub fn fit_circles(
        &mut self,
        circles: impl IntoIterator<Item = (Point, f32)>,
        viewport: Point,
    ) {
        let mut circles = circles.into_iter();
        let Some((first, radius)) = circles.next() else {
            *self = Self::default();
            return;
        };
        let (mut min_x, mut max_x) = (first.x - radius, first.x + radius);
        let (mut min_y, mut max_y) = (first.y - radius, first.y + radius);
        for (position, radius) in circles {
            min_x = min_x.min(position.x - radius);
            max_x = max_x.max(position.x + radius);
            min_y = min_y.min(position.y - radius);
            max_y = max_y.max(position.y + radius);
        }
        let available_width = (viewport.x - FIT_MARGIN).max(1.0);
        let available_height = (viewport.y - FIT_MARGIN).max(1.0);
        let content_width = (max_x - min_x).max(1.0);
        let content_height = (max_y - min_y).max(1.0);
        self.zoom = (available_width / content_width)
            .min(available_height / content_height)
            .clamp(MIN_ZOOM, FIT_MAX_ZOOM);
        self.pan = point(
            -(min_x + max_x) / 2.0 * self.zoom,
            -(min_y + max_y) / 2.0 * self.zoom,
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::float_cmp, reason = "the values are exact in binary")]
    use super::*;

    fn circle(x: f32, y: f32, radius: f32) -> (Point, f32) {
        (point(x, y), radius)
    }

    /// Architecture §7.4: fit, zoom at a point and the 0.1–8 limits, as the desktop draws them.
    #[test]
    fn graph_camera_matches_desktop() {
        let viewport = point(400.0, 300.0);
        let mut camera = GraphCamera::default();
        // Fit: the bounds (-20..110, -20..30) centred, zoomed to the tighter axis, at most 1.5.
        camera.fit_circles(
            [circle(0.0, 0.0, 20.0), circle(100.0, 20.0, 10.0)],
            viewport,
        );
        assert_eq!(camera.zoom, 1.5);
        assert_eq!(camera.pan, point(-67.5, -7.5));
        camera.fit_circles(
            [circle(-500.0, 0.0, 4.0), circle(500.0, 0.0, 4.0)],
            viewport,
        );
        assert!((camera.zoom - 336.0 / 1008.0).abs() < 1e-6);
        assert_eq!(camera.pan, point(0.0, 0.0));
        camera.fit_circles(
            [circle(-50_000.0, 0.0, 1.0), circle(50_000.0, 0.0, 1.0)],
            viewport,
        );
        assert_eq!(camera.zoom, MIN_ZOOM);
        camera.fit_circles(std::iter::empty(), viewport);
        assert_eq!(camera, GraphCamera::default());

        // Round trip at a non-zero pan.
        let camera = GraphCamera {
            pan: point(-20.0, 35.0),
            zoom: 2.0,
        };
        let size = point(350.0, 600.0);
        assert_eq!(
            camera.world_to_screen(point(10.0, -7.0), size),
            point(175.0, 321.0)
        );
        assert_eq!(
            camera.screen_to_world(point(175.0, 321.0), size),
            point(10.0, -7.0)
        );

        // Zoom at a point keeps the point under it, across the limits.
        let size = point(480.0, 720.0);
        for (requested, expected) in [(0.01, MIN_ZOOM), (2.5, 2.5), (10.0, MAX_ZOOM)] {
            let mut camera = GraphCamera {
                pan: point(16.0, -34.0),
                zoom: 0.8,
            };
            let pointer = point(180.0, 290.0);
            let world = camera.screen_to_world(pointer, size);
            camera.zoom_at(requested, pointer, size);
            assert_eq!(camera.zoom, expected);
            let back = camera.world_to_screen(world, size);
            assert!((back.x - pointer.x).abs() < 1e-3 && (back.y - pointer.y).abs() < 1e-3);
        }
    }
}
