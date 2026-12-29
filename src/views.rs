//! Small per-login caches of parsed metadata. Never store audio or tokens.
use crate::langue::tr;
use crate::{
    account::Result,
    catalog::{Collection, View},
    remote::{Answer, Job, SEARCH_TTL},
};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[path = "list_edits.rs"]
mod edits;
pub(crate) use edits::{Done, Edit, Outcome};

#[derive(Default)]
pub(super) struct Views {
    pages: VecDeque<(String, usize, Collection)>,
    versions: HashMap<String, (String, Instant)>,
    recent: VecDeque<(Instant, Answer)>,
    searches: VecDeque<(String, u64, Collection)>,
    contents: VecDeque<edits::Contents>,
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn fresh(saved: u64, now: u64) -> bool {
    now.checked_sub(saved).is_some_and(|age| age < SEARCH_TTL)
}

impl Views {
    pub fn remote(&mut self, job: Job, fetch: impl FnOnce(Job) -> Answer) -> Answer {
        // The catalog worker executes requests serially. A duplicate waiting
        // behind a successful search will hit RAM, even for paginated tabs.
        if let Some(key) = job.search_key() {
            let now = now_seconds();
            self.searches.retain(|(_, saved, _)| fresh(*saved, now));
            if let Some((_, _, page)) = self.searches.iter().find(|(k, _, _)| k == &key) {
                return job.cached_answer(page.clone());
            }
            if let Some((saved, page)) =
                crate::catalog::cached_search(&key).filter(|(saved, _)| fresh(*saved, now))
            {
                // A restart must not renew the lifetime of a stored page.
                self.remember(key, saved, page.clone());
                return job.cached_answer(page);
            }
            let answer = fetch(job);
            if let Some(page) = answer.search_page() {
                let saved = now_seconds();
                crate::catalog::save_search(&key, saved, &page);
                self.remember(key, saved, page);
            }
            return answer;
        }
        let now = Instant::now();
        self.recent.retain(|(until, _)| *until > now);
        for (_, reply) in &self.recent {
            match (&job, reply) {
                (Job::Detail(uri), Answer::Detail(old, _)) if uri == old => return reply.clone(),
                _ => {}
            }
        }
        let answer = fetch(job);
        let ttl = match &answer {
            Answer::Detail(uri, data)
                if uri.starts_with("spotify:album:") && data.tracks.items.len() <= 250 =>
            {
                86400
            }
            _ => return answer,
        };
        self.recent
            .push_front((now + Duration::from_secs(ttl), answer.clone()));
        self.recent.truncate(20);
        answer
    }
    fn remember(&mut self, key: String, saved: u64, page: Collection) {
        self.searches.push_front((key, saved, page));
        self.searches.truncate(20);
    }
    pub(super) fn invalidate(&mut self, id: &str) {
        self.pages.retain(|(key, _, _)| key != id);
        self.versions.remove(id);
    }
    fn observe(&mut self, id: &str, entry: &Value) {
        let snapshot = entry["snapshot_id"].as_str().unwrap_or_default();
        if self.versions.get(id).is_none_or(|(old, _)| old != snapshot) {
            self.invalidate(id);
        }
        if !snapshot.is_empty() {
            self.versions
                .insert(id.to_owned(), (snapshot.to_owned(), Instant::now()));
        }
    }
    pub fn unchanged(
        &mut self,
        id: &str,
        mut get: impl FnMut(&str) -> Result<Value>,
    ) -> Result<bool> {
        let Some((old, seen)) = self.versions.get(id) else {
            return Ok(false);
        };
        if seen.elapsed() < Duration::from_secs(120) {
            return Ok(true);
        }
        let meta = get(&format!("/v1/playlists/{id}?fields=snapshot_id"))?;
        let same = meta["snapshot_id"].as_str() == Some(old.as_str());
        self.observe(id, &meta);
        Ok(same)
    }
    pub fn all_lists(&mut self, mut get: impl FnMut(&str) -> Result<Value>) -> Result<Collection> {
        let mut all = Collection::default();
        loop {
            let page = self.page(View::Lists, "", all.fetched, false, &mut get)?;
            if page.more && (page.fetched == 0 || all.fetched + page.fetched > 50_000) {
                return Err(tr("Pagination des playlists incohérente.").into());
            }
            all.append(page);
            if !all.more {
                break;
            }
        }
        let mut seen = std::collections::HashSet::new();
        all.items.retain(|p| seen.insert(p.uri.clone()));
        super::likes::save_playlist("library", &all);
        Ok(all)
    }
    fn page_key(&self, id: &str, offset: usize) -> Option<String> {
        let (version, _) = self.versions.get(id)?;
        Some(format!("playlist-{id}-{version}-{offset}"))
    }
    pub fn page(
        &mut self,
        view: View,
        id: &str,
        offset: usize,
        refresh: bool,
        mut get: impl FnMut(&str) -> Result<Value>,
    ) -> Result<Collection> {
        let path = super::page_path(view, id, offset)?;
        let playlist = matches!(view, View::Playlist(_));
        if playlist {
            if refresh {
                self.invalidate(id);
            }
            if offset == 0 && self.versions.contains_key(id) {
                self.unchanged(id, &mut get)?;
            }
            if let Some((_, _, page)) = self
                .pages
                .iter()
                .find(|(key, n, _)| key == id && *n == offset)
            {
                return Ok(page.clone());
            }
            if let Some(page) = self
                .page_key(id, offset)
                .and_then(|key| super::likes::cached_playlist(&key))
            {
                return Ok(page);
            }
        }
        let raw = get(&path)?;
        let page = Collection::from_page(&raw, view == View::Lists)?;
        if view == View::Lists {
            for item in raw["items"].as_array().into_iter().flatten() {
                if let Some(key) = item["id"].as_str() {
                    self.observe(key, item);
                }
            }
        } else if playlist && self.versions.contains_key(id) {
            if let Some(key) = self.page_key(id, offset) {
                super::likes::save_playlist(&key, &page);
            }
            self.pages.push_front((id.to_owned(), offset, page.clone()));
            self.pages.truncate(48);
        }
        Ok(page)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn loads_every_list_page_and_keeps_raw_offset() {
        let mut v = Views::default();
        let mut calls = 0;
        let p=v.all_lists(|url|{
 calls+=1;
 if calls==1{
 assert!(url.ends_with("offset=0"));
 Ok(json!({"total":3,"items":[null,{"uri":"spotify:playlist:1234567890123456789012"}],"next":"yes"}))
 }else{
 assert!(url.ends_with("offset=2"));
 Ok(json!({"total":3,"items":[{"uri":"spotify:playlist:2234567890123456789012"}]}))
 }
 }).unwrap();
        assert_eq!((calls, p.items.len(), p.fetched, p.more), (2, 2, 3, false));
    }
    #[test]
    fn changing_playlist_version_evicts_old_pages() {
        let mut cache = Views::default();
        let id = "0123456789012345678901";
        let view = View::Playlist(0);
        cache
            .page(View::Lists, "", 0, false, |_| {
                Ok(json!({"items":[{"id":id,"snapshot_id":"one"}]}))
            })
            .unwrap();
        let load = |_: &str| Ok(json!({"items":[],"total":0}));
        cache.page(view, id, 0, false, load).unwrap();
        cache.page(view, id, 0, false, |_| panic!()).unwrap();
        cache.versions.get_mut(id).unwrap().1 -= Duration::from_secs(121);
        let mut calls = 0;
        cache
            .page(view, id, 0, false, |path| {
                calls += 1;
                if path.contains("fields=snapshot_id") {
                    Ok(json!({"snapshot_id":"two"}))
                } else {
                    load(path)
                }
            })
            .unwrap();
        assert_eq!(calls, 2);
        assert!(cache
            .page(view, id, 0, true, |_| Err("refresh".into()))
            .is_err());
    }
    #[test]
    fn short_search_cache_and_album_only() {
        let mut cache = Views::default();
        for key in ["spotify:artist:a", "spotify:album:b"] {
            cache.remote(Job::Detail(key.into()), |_| {
                Answer::Detail(key.into(), Default::default())
            });
        }
        cache.remote(Job::Detail("spotify:album:b".into()), |_| panic!());
        assert!(matches!(
            cache.remote(Job::Detail("spotify:artist:a".into()), |_| Answer::Error(
                "fresh".into()
            )),
            Answer::Error(_)
        ));
        cache.remote(Job::Search("a".into(), 0), |_| {
            Answer::Search("a".into(), 0, Box::default())
        });
        cache.remote(Job::Search("a".into(), 0), |_| panic!());
        cache.searches[0].1 = now_seconds() - SEARCH_TTL;
        assert!(matches!(
            cache.remote(Job::Search("a".into(), 0), |_| Answer::Error(
                "expired".into()
            )),
            Answer::Error(_)
        ));
    }

    #[test]
    fn reuse_pages_without_crossing_tabs_or_replaying_failed_requests() {
        let mut views = Views::default();
        let page = |q: &str, tab, offset| Job::Next(q.to_owned(), tab, offset);
        views.remote(page("Été  Bleu", 4, 10), |_| {
            Answer::Next("Été  Bleu".into(), 4, 10, Ok((vec![], Some(21))))
        });
        let hit = views.remote(page("  été bleu ", 4, 10), |_| panic!());
        assert!(matches!(hit, Answer::Next(q, 4, 10, Ok((_, Some(21)))) if q == "  été bleu "));
        let mut attempts = 0;
        for (k, offset) in [(1, 10), (4, 20), (4, 20)] {
            views.remote(page("été bleu", k, offset), |_| {
                attempts += 1;
                Answer::Next("été bleu".into(), k, offset, Err("429".into()))
            });
        }
        assert_eq!(attempts, 3);
        for i in 0..24 {
            views.remote(Job::Search(i.to_string(), 0), |_| {
                Answer::Search(i.to_string(), 0, Box::default())
            });
        }
        assert_eq!(views.searches.len(), 20);
        assert!(!fresh(100, 99));
        assert!(fresh(100, 100 + SEARCH_TTL - 1));
        assert!(!fresh(100, 100 + SEARCH_TTL));
    }

    #[test]
    fn search_cache_preserves_query_operators_and_skips_live_jobs() {
        let key = |q: &str| Job::Search(q.into(), 0).search_key();
        assert_ne!(key("a OR b"), key("a or b"));
        assert_ne!(key("artist:AbC"), key("artist:abc"));
        assert_ne!(key("\"a   b\""), key("\"a b\""));
        assert!(Job::Like("uri".into(), true).search_key().is_none());
        assert!(Job::Check(vec!["uri".into()]).search_key().is_none());
        assert!(Job::Next("x".into(), 99, 0).search_key().is_none());
    }
}
