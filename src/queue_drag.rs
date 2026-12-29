use crate::{
    app::{Action, App},
    panels::Pane,
    track_menu::Source,
};
pub(crate) struct Drag {
    from: usize,
    uri: String,
    x: i32,
    y: i32,
    remove: bool,
    pub moving: bool,
    pub cancelled: bool,
}
impl Drag {
    pub fn begin(a: &App, hit: Option<Action>, x: i32, y: i32) -> Option<Self> {
        let (from, remove) = match hit? {
            Action::PlayQueued(i) => (i, false),
            Action::RemoveQueued(i) => (i, true),
            _ => return None,
        };
        Some(Self {
            from,
            uri: a.player.queue.get(from)?.uri.clone(),
            x,
            y,
            remove,
            moving: false,
            cancelled: false,
        })
    }
    pub fn update(&mut self, a: &App, hit: Option<Action>, x: i32, y: i32) -> Option<Action> {
        if self.cancelled
            || !a.panel
            || a.pane != Pane::Queue
            || !a.can_edit_queue()
            || a.player
                .queue
                .get(self.from)
                .is_none_or(|t| t.uri != self.uri)
        {
            self.cancelled = true;
            return None;
        }
        self.moving |= (x - self.x).abs().max((y - self.y).abs()) >= 5;
        if !self.moving {
            return hit;
        }
        if self.remove {
            return None;
        }
        let to = match hit? {
            Action::PlayQueued(i)
            | Action::TrackDots(Source::Queued(i))
            | Action::RemoveQueued(i) => i,
            _ => return None,
        };
        if to == self.from {
            return None;
        }
        let rank = |i| {
            a.player
                .queue_order
                .iter()
                .position(|v| *v == i)
                .unwrap_or(i)
        };
        Some(Action::DropQueued(to, rank(to) > rank(self.from)))
    }
    pub fn finish(self, a: &mut App, hit: Option<Action>) -> Option<Action> {
        if self.cancelled {
            return None;
        }
        match hit? {
            Action::DropQueued(to, _) if self.moving && !self.remove => {
                a.move_queued(self.from, to)
            }
            Action::PlayQueued(i) if !self.moving && !self.remove && i == self.from => return hit,
            Action::RemoveQueued(i) if !self.moving && self.remove && i == self.from => {
                a.remove_queued(i)
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_preserves_click_and_cancels_stale_targets() {
        let mut a = App::new(false);
        a.demo = true;
        a.panel = true;
        a.pane = Pane::Queue;
        a.player.queue = ["a", "b", "c"]
            .map(|v| crate::player::Item {
                uri: v.into(),
                ..Default::default()
            })
            .to_vec();
        let start = Some(Action::PlayQueued(0));
        let end = Some(Action::PlayQueued(2));
        let mut d = Drag::begin(&a, start, 1, 1).unwrap();
        let click = d.update(&a, start, 2, 2);
        assert_eq!(d.finish(&mut a, click), start);
        let mut d = Drag::begin(&a, start, 1, 1).unwrap();
        let drop = d.update(&a, end, 1, 129);
        assert_eq!(drop, Some(Action::DropQueued(2, true)));
        assert_eq!(d.finish(&mut a, drop), None);
        assert_eq!(a.player.queue[2].uri, "a");
        let mut d = Drag::begin(&a, start, 1, 1).unwrap();
        a.player.queue.swap(0, 1);
        assert_eq!(d.update(&a, end, 1, 129), None);
        assert!(d.cancelled);
        assert_eq!(d.finish(&mut a, end), None);
        assert_eq!(a.player.queue[2].uri, "a");
    }
}
