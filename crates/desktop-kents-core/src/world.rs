//! Virtual desktop geometry: union of monitor work areas, per-monitor floor lines, negative
//! coordinates (monitors left of / above the primary one) and the virtual trash bin rectangle.
//!
//! Coordinate system: world pixels (physical pixels of the virtual desktop). Origin `(0, 0)` is
//! the top-left corner of the primary monitor; monitors positioned left/above it have negative
//! coordinates. A fullscreen overlay window covers `bounds`; the renderer translates world points
//! by `-bounds.origin`.

use crate::geometry::{Rect, WorkArea};
use bevy_ecs::prelude::Resource;
use std::cmp::Ordering;

/// Margin in base pixels between the work-area bottom edge (taskbar top) and the floor line.
pub const DEFAULT_FLOOR_MARGIN: f32 = 6.0;

/// Geometry of the virtual multi-monitor desktop at the current world scale.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct WorldGeometry {
    monitors: Vec<WorkArea>,
    bounds: Rect,
    /// Base-pixel margin between work-area bottom and floor line.
    pub floor_margin: f32,
    /// Runtime scale (character_scale × dpi_level). Base-pack pixels × world_scale = world pixels.
    pub world_scale: f32,
}

impl Default for WorldGeometry {
    fn default() -> Self {
        Self::from_work_areas(vec![WorkArea::new(0.0, 0.0, 1920.0, 1040.0)], 2.0)
    }
}

impl WorldGeometry {
    /// Builds geometry from monitor work areas (physical pixels). Empty/invalid input falls back to
    /// a single 1920×1080 work area so the simulation always has a floor.
    pub fn from_work_areas(areas: Vec<WorkArea>, world_scale: f32) -> Self {
        let mut geometry = Self {
            monitors: Vec::new(),
            bounds: Rect::default(),
            floor_margin: DEFAULT_FLOOR_MARGIN,
            world_scale: sanitize_scale(world_scale),
        };
        geometry.replace_monitors(areas);
        geometry
    }

    fn replace_monitors(&mut self, areas: Vec<WorkArea>) {
        self.monitors = areas
            .into_iter()
            .filter(|a| {
                a.w.is_finite()
                    && a.h.is_finite()
                    && a.x.is_finite()
                    && a.y.is_finite()
                    && a.w > 0.0
                    && a.h > 0.0
            })
            .collect();
        if self.monitors.is_empty() {
            self.monitors.push(WorkArea::new(0.0, 0.0, 1920.0, 1080.0));
        }
        self.recompute_bounds();
    }

    fn recompute_bounds(&mut self) {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for m in &self.monitors {
            min_x = min_x.min(m.x);
            min_y = min_y.min(m.y);
            max_x = max_x.max(m.x + m.w);
            max_y = max_y.max(m.y + m.h);
        }
        self.bounds = Rect::from_min_max(min_x, min_y, max_x, max_y);
    }

    /// Updates the monitor work areas (hot-plug / resolution change) keeping scale and margin.
    pub fn set_work_areas(&mut self, areas: Vec<WorkArea>) {
        self.replace_monitors(areas);
    }

    pub fn set_world_scale(&mut self, world_scale: f32) {
        self.world_scale = sanitize_scale(world_scale);
    }

    /// Monitor work areas in the order reported by the platform.
    pub fn monitors(&self) -> &[WorkArea] {
        &self.monitors
    }

    /// Union of all monitor work areas in world coordinates (may have negative origin).
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Converts a base-pack pixel value to world pixels.
    #[inline]
    pub fn px(&self, base_pixels: f32) -> f32 {
        base_pixels * self.world_scale
    }

    /// Index of the monitor whose horizontal span contains `x`, or the nearest monitor.
    pub fn monitor_index_at(&self, x: f32) -> usize {
        if let Some(i) = self.monitors.iter().position(|m| m.contains_x(x)) {
            return i;
        }
        self.monitors
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                a.distance_x(x)
                    .partial_cmp(&b.distance_x(x))
                    .unwrap_or(Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    pub fn monitor_at(&self, x: f32) -> &WorkArea {
        &self.monitors[self.monitor_index_at(x)]
    }

    /// Index of the work area containing `(x, y)`, else the nearest work area judged by
    /// horizontal distance first, then vertical distance. Used when a character leaves a window
    /// perch on stacked/offset multi-monitor layouts so the dismount lands on the right floor.
    pub fn monitor_index_near(&self, x: f32, y: f32) -> usize {
        if let Some(i) = self.monitors.iter().position(|m| {
            x >= m.x && x <= m.x + m.w && y >= m.y && y <= m.y + m.h
        }) {
            return i;
        }
        let vertical_distance = |m: &WorkArea| -> f32 {
            if y < m.y {
                m.y - y
            } else if y > m.y + m.h {
                y - (m.y + m.h)
            } else {
                0.0
            }
        };
        self.monitors
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                a.distance_x(x)
                    .total_cmp(&b.distance_x(x))
                    .then_with(|| vertical_distance(a).total_cmp(&vertical_distance(b)))
            })
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    /// Floor line of the monitor nearest to the point `(x, y)`.
    #[inline]
    pub fn floor_y_at_point(&self, x: f32, y: f32) -> f32 {
        let m = &self.monitors[self.monitor_index_near(x, y)];
        m.y + m.h - self.floor_margin * self.world_scale
    }

    /// Floor line (world y of the bottom edge of the work area) for the monitor at `x`.
    #[inline]
    pub fn floor_y_at(&self, x: f32) -> f32 {
        let m = self.monitor_at(x);
        m.y + m.h - self.floor_margin * self.world_scale
    }

    /// Clamps `x` so that a sprite of `half_width` world pixels stays inside the union bounds.
    pub fn clamp_x(&self, x: f32, half_width: f32) -> f32 {
        let lo = self.bounds.x + half_width;
        let hi = self.bounds.x + self.bounds.w - half_width;
        if lo >= hi {
            self.bounds.center().x
        } else {
            x.clamp(lo, hi)
        }
    }

    /// Clamps a point to the horizontal range of a specific monitor.
    pub fn clamp_x_to_monitor(&self, monitor: usize, x: f32, half_width: f32) -> f32 {
        let m = self.monitors[monitor.min(self.monitors.len() - 1)];
        let lo = m.x + half_width;
        let hi = m.x + m.w - half_width;
        if lo >= hi {
            m.x + m.w * 0.5
        } else {
            x.clamp(lo, hi)
        }
    }

    /// Horizontal span of monitor `index`.
    pub fn monitor_span(&self, index: usize) -> (f32, f32) {
        let m = self.monitors[index.min(self.monitors.len() - 1)];
        (m.x, m.x + m.w)
    }

    /// Centre x of monitor `index`.
    pub fn monitor_center_x(&self, index: usize) -> f32 {
        let m = self.monitors[index.min(self.monitors.len() - 1)];
        m.x + m.w * 0.5
    }

    /// Index of the monitor furthest to the right (the virtual trash bin lives there).
    pub fn rightmost_monitor(&self) -> usize {
        self.monitors
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                (a.x + a.w)
                    .partial_cmp(&(b.x + b.w))
                    .unwrap_or(Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    /// Rectangle of the virtual trash bin (world coordinates), `size` world pixels square, sitting
    /// on the floor of the rightmost monitor.
    pub fn trash_rect(&self, size: f32) -> Rect {
        let m = self.monitors[self.rightmost_monitor()];
        let floor = m.y + m.h - self.floor_margin * self.world_scale;
        let margin = self.px(14.0);
        Rect::new(
            m.x + m.w - margin - size,
            floor - size - self.px(2.0),
            size,
            size,
        )
    }

    /// True when `p` lies inside the union bounds of the virtual desktop.
    pub fn contains_point(&self, p: crate::geometry::Vec2) -> bool {
        self.bounds.contains(p)
    }

    /// True when `p` lies inside one of the work areas (not on a taskbar / gap).
    pub fn in_work_area(&self, p: crate::geometry::Vec2) -> bool {
        self.monitors.iter().any(|m| m.rect().contains(p))
    }
}

fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(0.5, 16.0)
    } else {
        2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Vec2;

    fn dual_monitor() -> WorldGeometry {
        // Left monitor positioned left of the primary: negative coordinates.
        WorldGeometry::from_work_areas(
            vec![
                WorkArea::new(-1920.0, 0.0, 1920.0, 1040.0),
                WorkArea::new(0.0, 0.0, 2560.0, 1400.0),
            ],
            2.0,
        )
    }

    #[test]
    fn union_bounds_support_negative_coordinates() {
        let g = dual_monitor();
        assert_eq!(g.bounds().x, -1920.0);
        assert_eq!(g.bounds().right(), 2560.0);
        assert_eq!(g.bounds().bottom(), 1400.0);
        assert!(g.contains_point(Vec2::new(-1800.0, 500.0)));
        assert!(!g.contains_point(Vec2::new(-2000.0, 500.0)));
    }

    #[test]
    fn floor_depends_on_monitor_and_scale() {
        let mut g = dual_monitor();
        assert_eq!(g.floor_y_at(-100.0), 1040.0 - 12.0);
        assert_eq!(g.floor_y_at(500.0), 1400.0 - 12.0);
        assert_eq!(g.floor_y_at(2600.0), 1400.0 - 12.0); // nearest = right monitor
        g.set_world_scale(4.0);
        assert_eq!(g.floor_y_at(-100.0), 1040.0 - 24.0);
        assert_eq!(g.px(10.0), 40.0);
    }

    #[test]
    fn empty_monitors_fall_back_to_default() {
        let g = WorldGeometry::from_work_areas(vec![], 2.0);
        assert_eq!(g.monitors().len(), 1);
        assert_eq!(g.bounds().w, 1920.0);
        assert!(g.floor_y_at(100.0) > 0.0);
    }

    #[test]
    fn trash_rect_on_rightmost_monitor_floor() {
        let g = dual_monitor();
        let r = g.trash_rect(112.0);
        assert!(r.x > 2560.0 - 14.0 * 2.0 - 112.0 - 0.01);
        assert_eq!(r.right(), 2560.0 - 14.0 * 2.0);
        assert_eq!(r.bottom(), 1400.0 - 12.0 - 4.0);
        assert!(g.bounds().contains(r.center()));
    }

    #[test]
    fn clamp_x_respects_bounds() {
        let g = dual_monitor();
        assert_eq!(g.clamp_x(-5000.0, 30.0), -1920.0 + 30.0);
        assert_eq!(g.clamp_x(5000.0, 30.0), 2560.0 - 30.0);
        assert_eq!(g.clamp_x(100.0, 30.0), 100.0);
    }

    #[test]
    fn point_near_monitor_supports_stacked_offset_monitors_and_scale() {
        let mut g = WorldGeometry::from_work_areas(
            vec![
                WorkArea::new(0.0, 0.0, 1920.0, 1040.0),
                WorkArea::new(1920.0, 300.0, 1280.0, 720.0),
            ],
            2.0,
        );
        assert_eq!(g.monitor_index_near(1000.0, 500.0), 0);
        assert_eq!(g.monitor_index_near(2500.0, 500.0), 1);
        // Right offset monitor starts at y=300: its floor is 300+720-12 = 1008.
        assert!((g.floor_y_at_point(2500.0, 420.0) - 1008.0).abs() < 0.01);
        assert!((g.floor_y_at_point(1000.0, 500.0) - (1040.0 - 12.0)).abs() < 0.01);
        // Point above the right monitor still resolves to it by horizontal proximity.
        assert_eq!(g.monitor_index_near(2500.0, 100.0), 1);
        // Far outside picks the closest horizontal work area.
        assert_eq!(g.monitor_index_near(-500.0, 500.0), 0);
        assert_eq!(g.monitor_index_near(5000.0, 500.0), 1);
        g.set_world_scale(3.0);
        assert!((g.floor_y_at_point(2500.0, 420.0) - (1020.0 - 18.0)).abs() < 0.01);
    }
}
