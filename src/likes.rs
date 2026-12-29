//! Synchronisation paginée. None = ligne pas encore téléchargée,
//! Some(Item::default()) = titre non disponible dans ce marché.
use super::{Collection, Reply, MISSING, UNAVAILABLE};
use crate::langue::{a_traduire, tr};
use crate::{account::Result, player::Item};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
#[path = "likes_db.rs"]
mod db;
pub(crate) use db::{cached_playlist, renew_cache, restore_desktop, save_desktop, save_playlist};
pub(crate) use db::{cached_search, save_search};
const PAGE: usize = 50;
pub(super) const FRESH_FOR: Duration = Duration::from_secs(15 * 60);
const CHANGED: &str = a_traduire("Les likes ont changé pendant la synchronisation.");
type Slot = Option<Item>;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn remaining(checked: u64, now: u64) -> Duration {
    match now.checked_sub(checked) {
        Some(age) if checked != 0 => FRESH_FOR.saturating_sub(Duration::from_secs(age)),
        _ => Duration::ZERO, // Cache ancien ou horloge système reculée.
    }
}

#[derive(Default)]
pub(super) struct Mirror {
    rows: Vec<Slot>,
    started: bool,
    stored: bool,
    checked: u64,
}
impl Mirror {
    pub fn reset(&mut self) {
        db::clear();
        *self = Self::default();
    }
    fn persist(&mut self, range: Option<std::ops::Range<usize>>) {
        if cfg!(test) {
            self.stored = true;
            return;
        }
        self.stored = db::save(
            &self.rows,
            if self.stored { range } else { None },
            self.checked,
        );
    }
    pub(super) fn invalidate_freshness(&mut self) {
        self.checked = 0;
        // Une écriture peut précéder la première ouverture de Titres likés.
        if !cfg!(test) && !db::mark_checked(0) {
            self.stored = false;
        }
    }
    fn collection(&self, rows: &[Slot]) -> Collection {
        let mut c = Collection {
            total: self.rows.len(),
            ..Default::default()
        };
        for slot in rows {
            c.positions.push(match slot {
                None => MISSING,
                Some(t) if t.uri.is_empty() => UNAVAILABLE,
                Some(t) => {
                    c.items.push(t.clone());
                    c.items.len() - 1
                }
            });
        }
        c.fetched = c.positions.iter().filter(|&&i| i != MISSING).count();
        c
    }
    // A shuffled track and a later scroll can request the same page. Only
    // fill empty slots of the same fresh snapshot. Never advance its clock.
    pub(super) fn mix_page(
        &mut self,
        offset: usize,
        fetch: impl FnOnce() -> Option<Collection>,
    ) -> Option<Collection> {
        if let Some(page) = self.cached_page(offset) {
            return Some(page);
        }
        let page = fetch()?;
        if page.total == self.rows.len()
            && offset < page.total
            && !remaining(self.checked, now()).is_zero()
        {
            if let Ok(values) = slots(&page, offset) {
                let end = offset + values.len();
                let slice = &mut self.rows[offset..end];
                if slice.iter().all(Option::is_none) {
                    slice.clone_from_slice(&values);
                    self.persist(Some(offset..end));
                }
            }
        }
        Some(page)
    }
    fn cached_page(&self, offset: usize) -> Option<Collection> {
        if offset >= self.rows.len() || remaining(self.checked, now()).is_zero() {
            return None;
        }
        let end = (offset + PAGE).min(self.rows.len());
        let rows = &self.rows[offset..end];
        if rows.iter().any(Option::is_none) {
            return None;
        }
        let mut c = self.collection(rows);
        c.more = end < c.total;
        Some(c)
    }
    pub(super) fn publish(&self, cached: bool) -> Reply {
        let mut c = self.collection(&self.rows);
        c.more = c.fetched < c.total;
        if cached {
            Reply::RestoredLikes(Box::new(c), remaining(self.checked, now()))
        } else {
            Reply::Library(Box::new(c), false, self.stored)
        }
    }
    pub fn request(
        &mut self,
        offset: usize,
        refresh: bool,
        mut fetch: impl FnMut(usize) -> Result<Collection>,
    ) -> Result<Reply> {
        if !self.started && !cfg!(test) && offset == 0 {
            if let Some((rows, checked)) = db::restore() {
                self.rows = rows;
                self.checked = checked;
                self.stored = true;
                if !refresh {
                    self.started = true;
                    return Ok(self.publish(true));
                }
            }
        }
        if !refresh && offset > 0 && self.cached_page(offset).is_some() {
            // The UI can have holes that the shuffle worker has filled.
            // Publish the mirror to include overlaps without duplicating rows.
            return Ok(self.publish(self.stored));
        }
        let page = fetch(offset)?;
        if offset > 0 && page.total == self.rows.len() {
            let values = slots(&page, offset)?;
            let end = offset + values.len();
            if self.rows[offset..end].iter().all(Option::is_none) {
                self.rows[offset..end].clone_from_slice(&values);
                self.persist(Some(offset..end));
                return Ok(Reply::Page(super::View::Likes, offset, Box::new(page)));
            }
            // Scroll jumps may overlap the next already-loaded block.
            self.rows[offset..end].clone_from_slice(&values);
            self.persist(Some(offset..end));
            return Ok(self.publish(self.stored));
        }
        let head = if offset == 0 { page } else { fetch(0)? };
        let total = head.total;
        let prefix = slots(&head, 0)?;
        let len = prefix.len();
        let tail = anchor(&self.rows, &prefix).map(|i| &self.rows[i..]);
        let aligned = total == 0 || tail.is_some_and(|t| t.len() == total - len);
        if aligned
            && total == self.rows.len()
            && prefix.iter().zip(&self.rows).all(|(a, b)| {
                a.as_ref()
                    .zip(b.as_ref())
                    .is_some_and(|(x, y)| x.uri == y.uri && x.added == y.added)
            })
        {
            self.checked = now();
            if !self.stored {
                self.persist(None);
            } else if !cfg!(test) {
                self.stored = db::mark_checked(self.checked);
            }
            if !self.started {
                // Un rafraîchissement forcé au démarrage saute l'affichage du cache.
                self.started = true;
                return Ok(self.publish(false));
            }
            return Ok(Reply::Unchanged(super::View::Likes));
        }
        let mut next = prefix;
        next.resize_with(total, || None);
        if let Some(tail) = tail {
            repair(tail, &mut next[len..], len, total, &mut 8, &mut fetch)?;
        } else if !self.rows.is_empty() && total > len {
            // More than a page of new likes, or no usable anchor in the head.
            repair(&self.rows, &mut next[len..], len, total, &mut 8, &mut fetch)?;
        }
        let only_head = aligned && total >= self.rows.len();
        self.rows = next;
        self.started = true;
        self.checked = now();
        self.persist(only_head.then_some(0..len));
        Ok(self.publish(false))
    }
}

fn slots(page: &Collection, offset: usize) -> Result<Vec<Slot>> {
    if page.total > 1_000_000
        || offset > page.total
        || page.positions.len() != PAGE.min(page.total - offset)
    {
        return Err(tr(CHANGED).into());
    }
    Ok(page
        .positions
        .iter()
        .map(|&i| Some(page.items.get(i).cloned().unwrap_or_default()))
        .collect())
}

fn find(old: &[Slot], slot: &Slot) -> Option<usize> {
    let item = slot.as_ref().filter(|t| !t.uri.is_empty())?;
    old.iter().position(|v| {
        v.as_ref()
            .is_some_and(|t| t.uri == item.uri && t.added == item.added)
    })
}
// Return the index just after the matched range, including unavailable rows.
fn anchor(old: &[Slot], page: &[Slot]) -> Option<usize> {
    let (skip, last) = page
        .iter()
        .rev()
        .enumerate()
        .find(|(_, s)| s.as_ref().is_some_and(|t| !t.uri.is_empty()))?;
    let end = find(old, last)? + 1 + skip;
    (end <= old.len()).then_some(end)
}

// Once the newly added prefix is known, remaining changes are removals.
// Equal-length intervals are reusable. Bisect only the ones that shrank.
fn repair(
    old: &[Slot],
    out: &mut [Slot],
    base: usize,
    total: usize,
    budget: &mut usize,
    fetch: &mut impl FnMut(usize) -> Result<Collection>,
) -> Result<()> {
    if out.is_empty() || old.iter().all(Option::is_none) {
        return Ok(());
    }
    if old.len() == out.len() {
        out.clone_from_slice(old);
        return Ok(());
    }
    if *budget == 0 {
        return Ok(());
    }
    *budget -= 1;
    // With a partially filled cache, probe near a known track rather
    // than in the middle of an unloaded region.
    let max_start = out.len().saturating_sub(PAGE);
    let pivot = max_start / 2;
    let mid = old
        .iter()
        .enumerate()
        .filter(|(_, slot)| slot.as_ref().is_some_and(|t| !t.uri.is_empty()))
        .min_by_key(|(i, _)| i.abs_diff(pivot))
        .map_or(pivot, |(i, _)| i.min(max_start));
    let page = fetch(base + mid)?;
    if page.total != total {
        return Err(tr(CHANGED).into());
    }
    let rows = slots(&page, base + mid)?;
    let (before, rest) = out.split_at_mut(mid);
    let (center, after) = rest.split_at_mut(rows.len().min(rest.len()));
    center.clone_from_slice(&rows[..center.len()]);
    if let Some(i) = center.first().and_then(|v| find(old, v)) {
        repair(&old[..i], before, base, total, budget, fetch)?;
    }
    if let Some(i) = anchor(old, center) {
        repair(
            &old[i..],
            after,
            base + mid + center.len(),
            total,
            budget,
            fetch,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tracks(n: usize) -> Vec<Slot> {
        (0..n)
            .map(|i| {
                Some(Item {
                    uri: format!("spotify:track:{i:022}"),
                    ..Default::default()
                })
            })
            .collect()
    }
    fn page(rows: &[Slot], at: usize) -> Collection {
        let items = rows
            .iter()
            .skip(at)
            .take(PAGE)
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        Collection {
            positions: (0..items.len()).collect(),
            total: rows.len(),
            fetched: items.len(),
            items,
            ..Default::default()
        }
    }
    #[test]
    fn freshness_expires_even_if_the_clock_moves_backwards() {
        assert_eq!(remaining(123, 123), Duration::from_secs(900));
        assert_eq!(remaining(123, 1022), Duration::from_secs(1));
        assert_eq!(remaining(123, 1023), Duration::ZERO);
        assert_eq!(remaining(123, 122), Duration::ZERO);
        assert_eq!(remaining(0, 100), Duration::ZERO);
    }

    #[test]
    fn shuffle_reuses_only_complete_fresh_pages_until_a_like_changes() {
        let rows = tracks(114);
        let mut mirror = Mirror::default();
        mirror.request(0, false, |i| Ok(page(&rows, i))).unwrap();
        assert!(mirror.cached_page(0).unwrap().more);
        assert!(mirror.cached_page(50).is_none());
        mirror.request(100, false, |i| Ok(page(&rows, i))).unwrap();
        mirror.rows[101] = Some(Item::default());
        let last = mirror.cached_page(100).unwrap();
        assert_eq!((last.total, last.fetched, last.more), (114, 14, false));
        assert_eq!(last.positions[1], UNAVAILABLE);
        assert_eq!(last.positions[2], 1);
        assert!(mirror.cached_page(114).is_none());
        mirror.invalidate_freshness();
        assert!(mirror.cached_page(0).is_none());
        assert!(mirror.cached_page(100).is_none());
        let reply = mirror.request(0, true, |i| Ok(page(&rows, i))).unwrap();
        assert!(matches!(reply, Reply::Unchanged(super::super::View::Likes)));
        assert!(mirror.cached_page(100).is_some());
    }

    #[test]
    fn shuffle_then_scroll_shares_a_page_without_renewing_its_timestamp() {
        let rows = tracks(3500);
        let mut mirror = Mirror::default();
        mirror.request(0, false, |i| Ok(page(&rows, i))).unwrap();
        let checked = mirror.checked;
        assert!(mirror.mix_page(1100, || Some(page(&rows, 1100))).is_some());
        assert!(mirror
            .mix_page(1100, || panic!("duplicate shuffle"))
            .is_some());
        let reply = mirror
            .request(1100, false, |_| panic!("duplicate scroll"))
            .unwrap();
        assert!(matches!(reply, Reply::RestoredLikes(data, _) if data.fetched == 100 && data.more));
        assert_eq!(mirror.checked, checked);
        mirror.invalidate_freshness();
        mirror.mix_page(500, || Some(page(&rows, 500))).unwrap();
        assert!(mirror.rows[500].is_none());
    }

    #[test]
    fn overlaps_and_failed_refreshes_do_not_extend_freshness() {
        let rows = tracks(112);
        let mut mirror = Mirror {
            rows: rows.clone(),
            started: true,
            stored: true,
            checked: now() - FRESH_FOR.as_secs(),
        };
        assert!(mirror.cached_page(50).is_none());
        let reply = mirror.request(50, false, |i| Ok(page(&rows, i))).unwrap();
        assert!(matches!(reply, Reply::RestoredLikes(_, Duration::ZERO)));
        assert!(mirror.request(0, true, |_| Err("429".into())).is_err());
        assert!(mirror.cached_page(50).is_none());
    }

    #[test]
    fn first_forced_refresh_publishes_the_unchanged_snapshot() {
        let rows = tracks(105);
        let mut mirror = Mirror {
            rows: rows.clone(),
            stored: true,
            ..Default::default()
        };
        let reply = mirror
            .request(0, true, |i| {
                assert_eq!(i, 0);
                Ok(page(&rows, i))
            })
            .unwrap();
        assert!(matches!(reply, Reply::Library(data, false, true) if data.fetched == 105));
    }
    #[test]
    fn removals_in_large_library_fetch_only_changed_intervals() {
        let old = tracks(10000);
        for removals in [vec![50], vec![3560], vec![9999], vec![731, 732, 8490]] {
            let mut current = old.clone();
            for &i in removals.iter().rev() {
                current.remove(i);
            }
            let mut out = vec![None; current.len() - 50];
            let mut calls = 0;
            repair(&old[50..], &mut out, 50, current.len(), &mut 16, &mut |i| {
                calls += 1;
                Ok(page(&current, i))
            })
            .unwrap();
            assert!(calls <= 16);
            for (a, b) in out.iter().zip(&current[50..]) {
                assert_eq!(a.as_ref().unwrap().uri, b.as_ref().unwrap().uri);
            }
        }
    }

    #[test]
    fn phone_add_then_remove_with_unchanged_count() {
        let mut current = tracks(3517);
        let mut mirror = Mirror {
            rows: current.clone(),
            started: true,
            stored: true,
            checked: 0,
        };
        let mut calls = 0;
        let reply = mirror
            .request(0, true, |at| {
                calls += 1;
                Ok(page(&current, at))
            })
            .unwrap();
        assert!(matches!(reply, Reply::Unchanged(_)));
        assert_eq!(calls, 1);
        let fresh = Some(Item {
            uri: "spotify:track:aaaaaaaaaaaaaaaaaaaaaa".into(),
            ..Default::default()
        });
        current.insert(0, fresh);
        current.remove(2701);
        calls = 0;
        mirror
            .request(0, true, |at| {
                calls += 1;
                Ok(page(&current, at))
            })
            .unwrap();
        assert!(calls <= 9);
        for (a, b) in mirror.rows.iter().zip(&current) {
            assert_eq!(a.as_ref().unwrap().uri, b.as_ref().unwrap().uri);
        }
        current.insert(
            0,
            Some(Item {
                uri: "another".into(),
                ..Default::default()
            }),
        );
        calls = 0;
        mirror
            .request(0, true, |at| {
                calls += 1;
                Ok(page(&current, at))
            })
            .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(mirror.rows.len(), 3518);
    }
    #[test]
    fn failed_repair_keeps_previous_library() {
        let mut current = tracks(3517);
        let mut mirror = Mirror {
            rows: current.clone(),
            started: true,
            stored: true,
            checked: 0,
        };
        current.remove(3000);
        let result = mirror.request(0, true, |at| {
            if at == 0 {
                Ok(page(&current, at))
            } else {
                Err("429".into())
            }
        });
        assert!(result.is_err());
        assert_eq!(mirror.rows.len(), 3517);
        assert!(mirror.rows.iter().all(Option::is_some));
    }
}
