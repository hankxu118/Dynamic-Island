//! Shared geometry for the settings screen map and direct manipulation.
use super::App;
use crate::model::{Dock, TaskbarSpot};
use eframe::egui::{pos2, Pos2, Rect};

impl App {
    pub(crate) fn display_preview(&self, area: Rect) -> Vec<(usize, Rect, bool)> {
        if !area.is_positive() || !area.is_finite() {
            return Vec::new();
        }
        let mut desktop = Rect::NOTHING;
        let mut items = Vec::with_capacity(self.displays.len());
        let current = crate::display_layout::selected(&self.displays, self.island_display_id());
        for (index, d) in self.displays.iter().enumerate() {
            let b = d.bounds;
            let r = Rect::from_min_max(
                pos2(b.left as f32, b.top as f32),
                pos2(b.right as f32, b.bottom as f32),
            );
            if !r.is_positive() {
                continue;
            }
            desktop = desktop.union(r);
            items.push((index, r, current.is_some_and(|screen| d.id == screen.id)));
        }
        if items.is_empty() {
            return items;
        }
        let scale = (area.width() / desktop.width()).min(area.height() / desktop.height());
        for (_, r, _) in &mut items {
            *r = Rect::from_center_size(
                area.center() + (r.center() - desktop.center()) * scale,
                r.size() * scale,
            );
        }
        items
    }

    pub(crate) fn place_on_display(&mut self, area: Rect, point: Pos2) {
        let Some((index, screen, _)) = self
            .display_preview(area)
            .into_iter()
            .find(|(_, r, _)| r.contains(point))
        else {
            return;
        };
        let Some((dock, offset, spot)) = landing(screen, point) else {
            return;
        };
        // Direct placement chooses the physical display. Follow-pointer remains
        // available in the selector, but must not immediately undo this drop.
        self.settings.display_id = self.displays[index].id.clone();
        self.settings.player.floating_position = None;
        self.settings.dock = dock;
        self.settings.island_offset = offset;
        self.settings.taskbar = spot.is_some();
        if let Some(spot) = spot {
            self.settings.taskbar_spot = spot;
        }
    }
}

fn landing(screen: Rect, p: Pos2) -> Option<(Dock, i32, Option<TaskbarSpot>)> {
    if !screen.is_finite() || !screen.contains(p) {
        return None;
    }
    let view = screen.shrink(3.);
    if !view.is_positive() {
        return None;
    }
    let short = view.height().min(view.width());
    let shelf = view.bottom() - 0.14 * short;
    if p.y >= shelf {
        let x = (p.x - view.left()) / view.width();
        return Some((Dock::Bottom, 0, Some(TaskbarSpot::from_fraction(x))));
    }
    let edges = [
        (Dock::Top, p.y - view.top()),
        (Dock::Bottom, shelf - p.y),
        (Dock::Left, p.x - view.left()),
        (Dock::Right, view.right() - p.x),
    ];
    let (dock, _) = edges.into_iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
    let t = if dock.is_side() {
        (p.y - (view.top() + shelf) * 0.5)
            / ((shelf - view.top() - 0.36 * view.height()) * 0.5 - 4.).max(1.)
    } else {
        (p.x - view.center().x) / (view.width() * 0.34 - 4.).max(1.)
    };
    let offset = if t.abs() < 0.045 {
        0
    } else {
        (t.clamp(-1., 1.) * 100.).round() as i32
    };
    Some((dock, offset, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_map_shelf_and_four_sides_have_distinct_targets() {
        let r = Rect::from_min_max(pos2(100., 20.), pos2(300., 180.));
        for (p, dock) in [
            (pos2(200., 22.), Dock::Top),
            (pos2(200., 151.), Dock::Bottom),
            (pos2(101., 90.), Dock::Left),
            (pos2(290., 90.), Dock::Right),
        ] {
            let result = landing(r, p).unwrap();
            assert_eq!(result.0, dock);
            assert!(result.1.abs() < 5);
            assert!(result.2.is_none());
        }
        let spot = landing(r, pos2(246., 175.)).unwrap().2.unwrap();
        assert!((spot.fraction().unwrap() - 0.74).abs() < 0.02);
        assert_eq!(TaskbarSpot::parse(&spot.key()), spot);
        assert_eq!(TaskbarSpot::parse("free:12345"), TaskbarSpot::Auto);
        assert!(landing(r, pos2(90., 120.)).is_none());
    }
}
