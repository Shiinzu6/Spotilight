//! Ajouts et retraits dans les playlists, sans doublon. Le contenu complet d'une
//! playlist n'est relu que si sa version a changé : le quota Spotify est court.
use super::Views;
use crate::{
    account::{Method, Result},
    langue::tr,
    player::{spotify_uri, Item},
};
use serde_json::{json, Value};
use std::collections::HashSet;

const PAGE: usize = 100;
/// Au-delà, chercher un doublon coûterait trop de requêtes.
const LONGEST: usize = 2000;
/// Playlists dont la liste des titres reste en mémoire.
const KEPT: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Add(String),
    Remove(String),
    /// Nouvelle playlist privée, créée avec le titre.
    Create(String),
}
#[derive(Debug)]
pub(crate) enum Done {
    Added,
    /// Ajouté sans avoir pu chercher un doublon : playlist trop longue.
    Unchecked,
    Present,
    Removed,
    /// Playlist créée. L'ajout du titre peut avoir échoué ensuite.
    Created(Box<Item>, Option<String>),
    Failed(String),
}
#[derive(Debug)]
pub(crate) struct Outcome {
    pub edit: Edit,
    pub done: Done,
}

/// Titres d'une playlist pour une version précise.
pub(super) struct Contents {
    id: String,
    snapshot: String,
    uris: HashSet<String>,
}

type Api<'a> = &'a mut dyn FnMut(Method, &str, &str) -> Result<Value>;

fn key(list: &str) -> Result<&str> {
    list.strip_prefix("spotify:playlist:")
        .filter(|id| id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or_else(|| tr("Titre ou playlist invalide.").into())
}

impl Views {
    fn contents(&self, id: &str) -> Option<&Contents> {
        let (version, _) = self.versions.get(id)?;
        self.contents
            .iter()
            .find(|c| c.id == id && c.snapshot == *version)
    }
    /// Playlists connues pour contenir le titre, sans aucune requête.
    pub(crate) fn holding(&self, track: &str, lists: Vec<String>) -> Vec<String> {
        lists
            .into_iter()
            .filter(|uri| key(uri).is_ok_and(|id| self.seen_in(track, id)))
            .collect()
    }
    fn seen_in(&self, track: &str, id: &str) -> bool {
        if let Some(c) = self.contents(id) {
            return c.uris.contains(track);
        }
        let has = |page: &super::Collection| page.items.iter().any(|t| t.uri == track);
        if self.pages.iter().any(|(k, _, page)| k == id && has(page)) {
            return true;
        }
        (0..LONGEST)
            .step_by(50)
            .map_while(|at| {
                let page = self.page_key(id, at)?;
                super::super::likes::cached_playlist(&page)
            })
            .any(|page| has(&page))
    }
    /// `None` : playlist trop longue pour être vérifiée.
    fn contains(&mut self, track: &str, id: &str, api: Api) -> Result<Option<bool>> {
        if !self.versions.contains_key(id) {
            let meta = api(
                Method::Get,
                &format!("/v1/playlists/{id}?fields=snapshot_id"),
                "",
            )?;
            self.observe(id, &meta);
        } else {
            self.unchanged(id, |path| api(Method::Get, path, ""))?;
        }
        if let Some(c) = self.contents(id) {
            return Ok(Some(c.uris.contains(track)));
        }
        if self.seen_in(track, id) {
            return Ok(Some(true));
        }
        let mut uris = HashSet::new();
        let mut at = 0;
        loop {
            let page = api(
                Method::Get,
                &format!("/v1/playlists/{id}/items?fields=total,items(item(uri),track(uri))&limit={PAGE}&offset={at}"),
                "",
            )?;
            let bad = || tr("Format de réponse Spotify inconnu.").to_owned();
            let rows = page["items"].as_array().ok_or_else(bad)?;
            let total = page["total"].as_u64().ok_or_else(bad)? as usize;
            for row in rows {
                let uri = row["item"]["uri"].as_str().or(row["track"]["uri"].as_str());
                uris.extend(uri.map(str::to_owned));
            }
            if uris.contains(track) {
                return Ok(Some(true));
            }
            at += rows.len();
            if at >= total {
                break;
            }
            if total > LONGEST {
                return Ok(None);
            }
            if rows.is_empty() {
                return Err(bad());
            }
        }
        if let Some((snapshot, _)) = self.versions.get(id) {
            let snapshot = snapshot.clone();
            self.keep(id, snapshot, uris);
        }
        Ok(Some(false))
    }
    fn keep(&mut self, id: &str, snapshot: String, uris: HashSet<String>) {
        self.contents.retain(|c| c.id != id);
        self.contents.push_front(Contents {
            id: id.to_owned(),
            snapshot,
            uris,
        });
        self.contents.truncate(KEPT);
    }
    /// Après une écriture, la version suivante est connue par la réponse. Les
    /// pages, elles, seront relues : Spotify peut encore servir les anciennes.
    fn wrote(&mut self, id: &str, reply: &Value, change: impl FnOnce(&mut HashSet<String>)) {
        let current = self.contents(id).is_some();
        let old = self.contents.iter().position(|c| c.id == id);
        let old = old.and_then(|i| self.contents.remove(i));
        self.invalidate(id);
        if let (true, Some(mut c), Some(next)) = (current, old, reply["snapshot_id"].as_str()) {
            change(&mut c.uris);
            self.keep(id, next.to_owned(), c.uris);
        }
    }
    pub(crate) fn edit(&mut self, track: &str, edit: Edit, api: Api) -> Outcome {
        let done = self.apply(track, &edit, api).unwrap_or_else(Done::Failed);
        Outcome { edit, done }
    }
    fn apply(&mut self, track: &str, edit: &Edit, api: Api) -> Result<Done> {
        if !track.starts_with("spotify:track:") || spotify_uri(track).as_deref() != Some(track) {
            return Err(tr("Titre ou playlist invalide.").into());
        }
        match edit {
            Edit::Add(list) => {
                let id = key(list)?;
                let done = match self.contains(track, id, api)? {
                    Some(true) => return Ok(Done::Present),
                    Some(false) => Done::Added,
                    None => Done::Unchecked,
                };
                self.push(track, id, api)?;
                Ok(done)
            }
            Edit::Remove(list) => {
                let id = key(list)?;
                let body = json!({"items":[{"uri":track}]}).to_string();
                let path = format!("/v1/playlists/{id}/items");
                let reply = api(Method::Delete, &path, &body);
                self.settle(id, reply, |uris| {
                    uris.remove(track);
                })?;
                Ok(Done::Removed)
            }
            Edit::Create(name) => {
                let body = json!({"name":name,"public":false}).to_string();
                let reply = api(Method::Post, "/v1/me/playlists", &body)?;
                let mut item = super::super::parse(&reply, true)
                    .ok_or(tr("Format de réponse Spotify inconnu."))?;
                let id = key(&item.uri)?.to_owned();
                let failed = self.push(track, &id, api).err();
                item.album = super::super::song_count(failed.is_none().into());
                Ok(Done::Created(Box::new(item), failed))
            }
        }
    }
    // Jamais de second essai : une réponse perdue ne dit pas si l'ajout a eu lieu.
    fn push(&mut self, track: &str, id: &str, api: Api) -> Result<()> {
        let path = format!("/v1/playlists/{id}/items");
        let reply = api(Method::Post, &path, &json!({"uris":[track]}).to_string());
        self.settle(id, reply, |uris| {
            uris.insert(track.to_owned());
        })
    }
    fn settle(
        &mut self,
        id: &str,
        reply: Result<Value>,
        change: impl FnOnce(&mut HashSet<String>),
    ) -> Result<()> {
        match reply {
            Ok(value) => {
                self.wrote(id, &value, change);
                Ok(())
            }
            Err(reason) => {
                // État réel inconnu : tout relire avant la prochaine écriture.
                self.contents.retain(|c| c.id != id);
                self.invalidate(id);
                Err(reason)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "0123456789012345678901";
    const LIST: &str = "spotify:playlist:0123456789012345678901";
    const A: &str = "spotify:track:aaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "spotify:track:bbbbbbbbbbbbbbbbbbbbbb";

    /// Un Spotify de test : une seule playlist, et le journal des requêtes.
    struct Fake {
        uris: Vec<String>,
        version: usize,
        log: Vec<(Method, String)>,
        refuse: Option<Method>,
    }
    impl Fake {
        fn new(n: usize) -> Self {
            Self {
                uris: (0..n).map(|i| format!("spotify:track:{i:022}")).collect(),
                version: 0,
                log: vec![],
                refuse: None,
            }
        }
        fn api(&mut self, method: Method, path: &str, body: &str) -> Result<Value> {
            self.log.push((method, path.to_owned()));
            if self.refuse == Some(method) {
                return Err("429".into());
            }
            let sent: Value = serde_json::from_str(body).unwrap_or_default();
            match method {
                Method::Get if path.contains("/items?") => {
                    let at: usize = path.rsplit('=').next().unwrap().parse().unwrap();
                    let rows = self.uris.iter().skip(at).take(PAGE);
                    let rows: Vec<_> = rows.map(|u| json!({"item":{"uri":u}})).collect();
                    return Ok(json!({"total":self.uris.len(),"items":rows}));
                }
                Method::Get => {}
                Method::Post if path == "/v1/me/playlists" => {
                    assert_eq!(sent["public"], false);
                    return Ok(json!({"uri":LIST,"name":sent["name"],"items":{"total":0}}));
                }
                Method::Post => {
                    self.uris.push(sent["uris"][0].as_str().unwrap().into());
                    self.version += 1;
                }
                Method::Delete => {
                    let uri = sent["items"][0]["uri"].as_str().unwrap();
                    self.uris.retain(|u| u != uri);
                    self.version += 1;
                }
                Method::Put => panic!(),
            }
            Ok(json!({"snapshot_id":format!("v{}", self.version)}))
        }
        fn run(&mut self, views: &mut Views, track: &str, edit: Edit) -> Done {
            views
                .edit(track, edit, &mut |m, p, b| self.api(m, p, b))
                .done
        }
        fn count(&self, method: Method) -> usize {
            self.log.iter().filter(|(m, _)| *m == method).count()
        }
    }

    #[test]
    fn a_track_is_never_added_twice_and_the_second_check_is_cheap() {
        let (mut v, mut s) = (Views::default(), Fake::new(263));
        let add = || Edit::Add(LIST.into());
        assert!(matches!(s.run(&mut v, A, add()), Done::Added));
        // Une version, trois pages, un ajout.
        assert_eq!((s.count(Method::Get), s.count(Method::Post)), (4, 1));
        s.log.clear();
        assert!(matches!(s.run(&mut v, A, add()), Done::Present));
        assert!(matches!(s.run(&mut v, B, add()), Done::Added));
        // La playlist n'est pas relue : seulement sa version.
        assert_eq!((s.count(Method::Get), s.count(Method::Post)), (1, 1));
        assert_eq!(s.uris.len(), 265);
    }

    #[test]
    fn a_change_made_elsewhere_is_read_before_adding() {
        let (mut v, mut s) = (Views::default(), Fake::new(3));
        assert!(matches!(
            s.run(&mut v, A, Edit::Add(LIST.into())),
            Done::Added
        ));
        s.uris.push(B.into());
        s.version += 1;
        assert!(matches!(
            s.run(&mut v, B, Edit::Add(LIST.into())),
            Done::Present
        ));
    }

    #[test]
    fn failures_never_write_nor_remember_a_wrong_state() {
        let (mut v, mut s) = (Views::default(), Fake::new(3));
        s.refuse = Some(Method::Get);
        assert!(matches!(
            s.run(&mut v, A, Edit::Add(LIST.into())),
            Done::Failed(_)
        ));
        assert_eq!(s.count(Method::Post), 0);
        s.refuse = Some(Method::Post);
        assert!(matches!(
            s.run(&mut v, A, Edit::Add(LIST.into())),
            Done::Failed(_)
        ));
        assert_eq!(s.count(Method::Post), 1);
        assert!(v.holding(A, vec![LIST.into()]).is_empty());
        for (track, list) in [("spotify:track:x", LIST), (A, "spotify:playlist:../me")] {
            s.log.clear();
            let done = s.run(&mut v, track, Edit::Add(list.into()));
            assert!(matches!(done, Done::Failed(_)) && s.log.is_empty());
        }
    }

    #[test]
    fn very_long_playlists_cost_one_page() {
        let (mut v, mut s) = (Views::default(), Fake::new(LONGEST + 1));
        assert!(matches!(
            s.run(&mut v, A, Edit::Add(LIST.into())),
            Done::Unchecked
        ));
        assert_eq!(s.count(Method::Get), 2);
    }

    #[test]
    fn known_playlists_are_listed_without_any_request_and_can_be_left() {
        let (mut v, mut s) = (Views::default(), Fake::new(3));
        s.run(&mut v, A, Edit::Add(LIST.into()));
        v.observe(ID, &json!({"snapshot_id":"v1"}));
        assert_eq!(v.holding(A, vec![LIST.into()]), [LIST]);
        assert!(v.holding(B, vec![LIST.into()]).is_empty());
        assert!(matches!(
            s.run(&mut v, A, Edit::Remove(LIST.into())),
            Done::Removed
        ));
        assert_eq!(s.uris.len(), 3);
        v.observe(ID, &json!({"snapshot_id":"v2"}));
        assert!(v.holding(A, vec![LIST.into()]).is_empty());
    }

    #[test]
    fn a_new_private_playlist_receives_the_track() {
        let (mut v, mut s) = (Views::default(), Fake::new(0));
        let done = s.run(&mut v, A, Edit::Create("Été".into()));
        let Done::Created(item, None) = done else {
            panic!("{done:?}")
        };
        assert_eq!(
            (item.name.as_str(), item.album.as_str()),
            ("Été", "1 titre")
        );
        assert_eq!(s.uris, [A]);
    }
}
