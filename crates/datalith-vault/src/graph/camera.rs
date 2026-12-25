use super::{Point, point};

use super::model::ViewNode;

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pan: Point,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pan: Point::default(),
            zoom: 1.0,
        }
    }
}

impl Camera {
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

    pub fn zoom_at(&mut self, zoom: f32, pointer: Point, viewport: Point) {
        let world = self.screen_to_world(pointer, viewport);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = point(
            world.x.mul_add(-self.zoom, pointer.x - viewport.x / 2.0),
            world.y.mul_add(-self.zoom, pointer.y - viewport.y / 2.0),
        );
    }

    pub fn fit(&mut self, nodes: &[ViewNode], viewport: Point) {
        self.fit_with_minimum(nodes, viewport, MIN_ZOOM);
    }
    pub fn fit_with_minimum(&mut self, nodes: &[ViewNode], viewport: Point, minimum: f32) {
        let Some(first) = nodes.first() else {
            *self = Self::default();
            return;
        };
        let (mut min_x, mut max_x) = (
            first.position.x - first.radius,
            first.position.x + first.radius,
        );
        let (mut min_y, mut max_y) = (
            first.position.y - first.radius,
            first.position.y + first.radius,
        );
        for node in nodes.iter().skip(1) {
            min_x = min_x.min(node.position.x - node.radius);
            max_x = max_x.max(node.position.x + node.radius);
            min_y = min_y.min(node.position.y - node.radius);
            max_y = max_y.max(node.position.y + node.radius);
        }
        let available_width = (viewport.x - 64.0).max(1.0);
        let available_height = (viewport.y - 64.0).max(1.0);
        let content_width = (max_x - min_x).max(1.0);
        let content_height = (max_y - min_y).max(1.0);
        self.zoom = (available_width / content_width)
            .min(available_height / content_height)
            .clamp(minimum.clamp(0.0, MIN_ZOOM), 1.5);
        self.pan = point(
            -(min_x + max_x) / 2.0 * self.zoom,
            -(min_y + max_y) / 2.0 * self.zoom,
        );
    }
}
