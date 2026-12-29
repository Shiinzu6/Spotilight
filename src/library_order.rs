//! Per-PC library layout. Playlist views and playback still use catalog indices.
use crate::langue::tr;
use crate::{
    app::{Action, App},
    catalog::View,
    player::Item,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs};

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    pinned: Vec<String>,
    normal: Vec<String>,
}

pub struct Drag {
    source: String,
    start: (i32, i32),
    dragging: bool,
    target: Option<String>,
}

#[derive(Default)]
pub struct Order {
    saved: Saved,
    catalog: Vec<String>,
    display: Vec<usize>,
    pub drag: Option<Drag>,
}

fn path() -> std::path::PathBuf {
    crate::engine::home().join("ordre-bibliotheque.json")
}

impl Order {
    pub fn load() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        let saved = fs::read(path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            saved,
            ..Default::default()
        }
    }
    fn save(&self) -> std::io::Result<()> {
        let path = path();
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(&self.saved)?)?;
        fs::rename(tmp, path)
    }
    pub fn pinned(&self, uri: &str) -> bool {
        self.saved.pinned.iter().any(|id| id == uri)
    }
    pub fn index(&self, slot: usize) -> usize {
        self.display.get(slot).copied().unwrap_or(slot)
    }
    pub fn refresh(&mut self, items: &[Item]) {
        if self.catalog.len() == items.len()
            && self.catalog.iter().zip(items).all(|(id, t)| id == &t.uri)
        {
            return;
        }
        self.catalog = items.iter().map(|t| t.uri.clone()).collect();
        let ranks: HashMap<_, _> = self
            .saved
            .pinned
            .iter()
            .chain(&self.saved.normal)
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        self.display = (0..items.len()).collect();
        self.display.sort_by_key(|&i| {
            ranks
                .get(items[i].uri.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
    }
    fn place(&mut self, id: &str, dest: Option<&str>, items: &[Item]) -> bool {
        self.refresh(items);
        if !self.catalog.iter().any(|s| s == id) {
            return false;
        }
        let mut order = self
            .display
            .iter()
            .map(|&i| self.catalog[i].clone())
            .collect::<Vec<_>>();
        let mut count = order.iter().take_while(|uri| self.pinned(uri)).count();
        let from = order.iter().position(|u| u == id).unwrap();
        let was = from < count;
        // An empty destination denotes the fixed liked songs card.
        let (to, pin) = match dest {
            Some("") => (0, true),
            Some(target) => {
                let Some(i) = order.iter().position(|u| u == target) else {
                    return false;
                };
                (i, i < count)
            }
            None if was => (count - 1, false),
            None => (0, true),
        };
        if from == to && was == pin {
            return false;
        }
        let moving = order.remove(from);
        order.insert(to, moving);
        count = count - usize::from(was) + usize::from(pin);
        // Keep preferences for playlists not loaded yet, including other pages.
        let mut normal = order.split_off(count);
        for id in &self.saved.pinned {
            if !self.catalog.contains(id) {
                order.push(id.clone())
            }
        }
        for id in &self.saved.normal {
            if !self.catalog.contains(id) {
                normal.push(id.clone())
            }
        }
        self.saved = Saved {
            pinned: order,
            normal,
        };
        self.catalog.clear();
        self.refresh(items);
        true
    }
    pub fn cancel_card(&mut self) {
        if let Some(drag) = &mut self.drag {
            drag.source.clear();
            drag.target = None;
        }
    }
    pub fn indicator(&self, id: &str) -> Option<bool> {
        let drag = self.drag.as_ref()?;
        if !drag.dragging || drag.target.as_deref() != Some(id) || id == drag.source {
            return None;
        }
        let rank = |v: &str| self.display.iter().position(|&i| self.catalog[i] == v);
        Some(rank(id) > rank(&drag.source))
    }
}
impl App {
    pub fn arrange_playlist(&mut self, source: &str, dest: Option<&str>) {
        if !self.order.place(source, dest, &self.web.lists.items) {
            return;
        }
        if dest.is_none() {
            self.rail.jump(0);
        }
        if !self.demo && !cfg!(test) && self.order.save().is_err() {
            self.tell(tr("Impossible d’enregistrer l’ordre de la bibliothèque."));
        } else if dest.is_none() {
            self.tell(if self.order.pinned(source) {
                tr("Épinglé dans la bibliothèque.")
            } else {
                tr("Retiré des épingles de la bibliothèque.")
            });
        }
    }
    pub fn toggle_playlist_pin(&mut self, i: usize) {
        if let Some(item) = self.web.lists.items.get(i) {
            let id = item.uri.clone();
            self.arrange_playlist(&id, None);
        }
    }
    pub fn start_card(&mut self, i: usize, x: i32, y: i32) {
        if let Some(item) = self.web.lists.items.get(i) {
            self.rail.jump(self.rail.pos);
            self.order.drag = Some(Drag {
                source: item.uri.clone(),
                start: (x, y),
                dragging: false,
                target: None,
            });
        }
    }
    pub fn move_card(&mut self, x: i32, y: i32, target: Option<Action>) -> bool {
        let Some(drag) = &mut self.order.drag else {
            return false;
        };
        if drag.source.is_empty() {
            return false;
        }
        drag.dragging |= (drag.start.0 - x).abs().max((drag.start.1 - y).abs()) >= 5;
        drag.target = match target {
            Some(Action::Go(View::Playlist(i))) => {
                self.web.lists.items.get(i).map(|p| p.uri.clone())
            }
            Some(Action::Go(View::Likes)) => Some(String::new()),
            _ => None,
        };
        drag.dragging
    }
    pub fn drop_card(&mut self) -> Option<Action> {
        let drag = self.order.drag.take()?;
        let target = drag.target?;
        if drag.dragging {
            self.arrange_playlist(&drag.source, Some(&target));
            None
        } else {
            self.web
                .lists
                .items
                .iter()
                .position(|p| p.uri == drag.source && target == drag.source)
                .map(|i| Action::Go(View::Playlist(i)))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn items() -> Vec<Item> {
        ["A", "B", "C", "D"]
            .into_iter()
            .map(|id| Item {
                uri: id.into(),
                ..Default::default()
            })
            .collect()
    }
    #[test]
    fn reorder_pin_and_restore_without_mutating_catalog() {
        let mut data = items();
        let mut o = Order::default();
        o.place("C", Some("A"), &data);
        assert_eq!(o.display, [2, 0, 1, 3]);
        o.place("D", None, &data);
        assert_eq!(o.display, [3, 2, 0, 1]);
        assert!(o.pinned("D"));
        let bytes = serde_json::to_vec(&o.saved).unwrap();
        let mut restored = Order {
            saved: serde_json::from_slice(&bytes).unwrap(),
            ..Default::default()
        };
        data.reverse();
        restored.refresh(&data);
        assert_eq!(restored.display, [0, 1, 3, 2]);
        restored.place("C", Some("D"), &data);
        assert!(restored.pinned("C"));
        restored.place("C", None, &data);
        assert!(!restored.pinned("C"));
        assert_eq!(restored.display, [0, 1, 3, 2]);
    }
    #[test]
    fn press_navigates_but_drag_reorders() {
        let mut a = App::new(false);
        a.web.lists.items = items();
        a.start_card(1, 10, 20);
        a.move_card(12, 21, Some(Action::Go(View::Playlist(1))));
        assert_eq!(a.drop_card(), Some(Action::Go(View::Playlist(1))));
        a.start_card(1, 10, 20);
        a.move_card(90, 20, Some(Action::Go(View::Playlist(3))));
        assert_eq!(a.drop_card(), None);
        assert_eq!(a.order.display, [0, 2, 3, 1]);
        a.start_card(1, 10, 20);
        a.order.cancel_card();
        a.move_card(33, 50, Some(Action::Go(View::Playlist(3))));
        assert_eq!(a.drop_card(), None);
        assert_eq!(a.order.display, [0, 2, 3, 1]);
    }
}
