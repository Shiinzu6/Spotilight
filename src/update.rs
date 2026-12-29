//! Mises à jour : dernière version publiée sur GitHub, installée seulement au clic.
//! Le remplacement de l'app est propre au système, dans `platform::update`.
use crate::{
    langue::{a_traduire, tr},
    platform::{
        http::{self, Failure, Reply},
        update as system,
    },
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    sync::mpsc::{channel, Receiver, Sender, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const REPO: &str = "/Shiinzu6/Spotilight/releases";
const MAX_SIZE: usize = 60_000_000;
const MAX_REDIRECTS: usize = 3;
const FIRST: Duration = Duration::from_secs(10);
/// Délai entre deux vérifications automatiques, réussies ou non.
const HOURLY: Duration = Duration::from_secs(3600);

const NETWORK: &str = a_traduire("GitHub ne répond pas. Vérifie ta connexion.");
const UNREADABLE: &str = a_traduire("Impossible de vérifier les mises à jour. Réessaie plus tard.");
const DOWNLOAD: &str = a_traduire("Le téléchargement a échoué. Réessaie.");
const CORRUPT: &str = a_traduire("Le fichier reçu est incorrect. Rien n’a été installé.");

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    /// Aucune version plus récente.
    Latest,
    /// Une version plus récente attend le clic.
    Available,
    /// Pourcentage reçu, 0 à 100.
    Downloading(u8),
    /// Fichier reçu et vérifié, préparation du remplacement.
    Installing,
    /// Message déjà traduit. Un nouveau clic réessaie.
    Failed(String),
}
/// Version publiée, plus récente que celle-ci.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Release {
    version: String,
    size: usize,
    /// SHA-256 en hexadécimal minuscule.
    digest: String,
}
enum Event {
    Checked(Result<Option<Release>, String>),
    Progress(u8),
    Verified,
    Prepared(Result<(), String>),
}
#[derive(Default)]
pub struct Updater {
    pub status: Status,
    /// Version proposée, sans « v », vide si aucune.
    pub version: String,
    release: Option<Release>,
    /// Présent tant qu'un travail est en cours.
    events: Option<Receiver<Event>>,
    /// Prochaine vérification automatique.
    next: Option<Instant>,
    quit: bool,
}
impl Updater {
    /// Appelé à chaque battement de l'app (40 ms). `auto` : vérifier au
    /// démarrage puis toutes les heures. Vrai s'il faut redessiner.
    pub fn tick(&mut self, auto: bool) -> bool {
        let now = Instant::now();
        let next = *self.next.get_or_insert(now + FIRST);
        if auto && now >= next && self.events.is_none() && !self.busy() {
            // Discrète : l'état affiché ne change qu'avec une réponse.
            self.start_check();
        }
        let mut changed = false;
        while let Some(events) = &self.events {
            match events.try_recv() {
                Ok(event) => changed |= self.receive(event),
                Err(TryRecvError::Empty) => break,
                // Le thread s'est arrêté sans conclure.
                Err(TryRecvError::Disconnected) => {
                    let error = Err(tr(DOWNLOAD).into());
                    changed |= self.receive(match self.status {
                        Status::Downloading(_) | Status::Installing => Event::Prepared(error),
                        _ => Event::Checked(Err(tr(UNREADABLE).into())),
                    });
                }
            }
        }
        changed
    }
    /// Vérification demandée par un clic.
    pub fn check(&mut self) {
        if self.busy() {
            return;
        }
        // Une vérification automatique déjà partie devient celle du clic.
        if self.events.is_none() {
            self.start_check();
        }
        self.status = Status::Checking;
    }
    /// Clic sur « Mettre à jour » : télécharge, vérifie, prépare, puis demande à quitter.
    pub fn install(&mut self) {
        if self.busy() {
            return;
        }
        let Some(release) = self.release.clone() else {
            return;
        };
        if let Some(reason) = system::obstacle() {
            self.status = Status::Failed(reason.into());
            return;
        }
        self.status = Status::Downloading(0);
        // Remplace au besoin une vérification automatique, dont la réponse est ignorée.
        self.start(move |tx| {
            let result = download(&release, http::download, |percent| {
                let _ = tx.send(Event::Progress(percent));
            })
            .and_then(|package| {
                let _ = tx.send(Event::Verified);
                system::prepare(&package, &release.version)
            });
            Event::Prepared(result)
        });
    }
    /// Une version plus récente est connue (proposée, en cours ou en échec).
    pub fn offered(&self) -> bool {
        !self.version.is_empty()
    }
    /// Vrai une seule fois, quand tout est prêt : fermer l'app normalement.
    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.quit)
    }
    /// Travail visible en cours. Une vérification automatique n'en est pas un.
    fn busy(&self) -> bool {
        matches!(
            self.status,
            Status::Checking | Status::Downloading(_) | Status::Installing
        )
    }
    fn start_check(&mut self) {
        self.start(|_| Event::Checked(latest()));
    }
    fn start(&mut self, work: impl FnOnce(&Sender<Event>) -> Event + Send + 'static) {
        let (tx, rx) = channel();
        self.events = Some(rx);
        thread::spawn(move || {
            let last = work(&tx);
            let _ = tx.send(last);
        });
    }
    fn receive(&mut self, event: Event) -> bool {
        match event {
            Event::Progress(percent) => self.status = Status::Downloading(percent),
            Event::Verified => self.status = Status::Installing,
            Event::Prepared(result) => {
                self.events = None;
                match result {
                    // « Installation » reste affiché jusqu'à la fermeture.
                    Ok(()) => self.quit = true,
                    Err(message) => self.status = Status::Failed(message),
                }
            }
            Event::Checked(result) => {
                self.events = None;
                self.next = Some(Instant::now() + HOURLY);
                match result {
                    Ok(release) => {
                        self.status = if release.is_some() {
                            Status::Available
                        } else {
                            Status::Latest
                        };
                        self.version = release
                            .as_ref()
                            .map_or(String::new(), |r| r.version.clone());
                        self.release = release;
                    }
                    Err(message) if self.status == Status::Checking => {
                        self.status = Status::Failed(message)
                    }
                    // Échec d'une vérification automatique : rien à montrer.
                    Err(_) => return false,
                }
            }
        }
        true
    }
}

fn latest() -> Result<Option<Release>, String> {
    let reply = http::request(
        "api.github.com",
        "GET",
        &format!("/repos{REPO}/latest"),
        "Accept: application/vnd.github+json\r\n",
        "",
        || {},
    )
    .map_err(|_| tr(NETWORK))?;
    if reply.status != 200 {
        return Err(tr(UNREADABLE).into());
    }
    parse_release(&reply.body, env!("CARGO_PKG_VERSION")).ok_or_else(|| tr(UNREADABLE).into())
}
/// « A.B.C », sans signe, zéro de tête ni suffixe.
fn parse_version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.').map(|p| p.parse().ok());
    let version = [parts.next()??, parts.next()??, parts.next()??];
    let [a, b, c] = version;
    (format!("{a}.{b}.{c}") == text).then_some(version)
}
/// `None` : réponse refusée. `Some(None)` : rien de plus récent que `current`.
fn parse_release(body: &[u8], current: &str) -> Option<Option<Release>> {
    let json: Value = serde_json::from_slice(body).ok()?;
    if json["draft"] != false || json["prerelease"] != false {
        return None;
    }
    let version = json["tag_name"].as_str()?.strip_prefix('v')?;
    if parse_version(version)? <= parse_version(current)? {
        return Some(None);
    }
    let asset = json["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == system::ASSET)?;
    let size = usize::try_from(asset["size"].as_u64()?).ok()?;
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    let valid = (1..=MAX_SIZE).contains(&size)
        && digest.len() == 64
        && digest.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| {
        Some(Release {
            version: version.into(),
            size,
            digest: digest.to_ascii_lowercase(),
        })
    })
}
fn allowed_host(host: &str) -> bool {
    host == "github.com"
        || host
            .strip_suffix(".githubusercontent.com")
            .is_some_and(|sub| {
                sub.split('.').all(|label| {
                    !label.is_empty()
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            })
}
/// Hôte et chemin d'une redirection permise.
fn redirect(location: &str) -> Option<(String, String)> {
    let rest = location.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    (allowed_host(host) && path.bytes().all(|b| b.is_ascii_graphic()))
        .then(|| (host.into(), path.into()))
}
/// Rend le fichier seulement si sa taille et son SHA-256 sont ceux annoncés.
fn download(
    release: &Release,
    mut get: impl FnMut(&str, &str, usize, &mut dyn FnMut(usize)) -> Result<Reply, Failure>,
    mut progress: impl FnMut(u8),
) -> Result<Vec<u8>, String> {
    let mut host = String::from("github.com");
    let mut path = format!("{REPO}/download/v{}/{}", release.version, system::ASSET);
    let mut shown = 0;
    for _ in 0..=MAX_REDIRECTS {
        let reply = get(&host, &path, release.size, &mut |received| {
            let percent = (received as u64 * 100 / release.size as u64).min(100) as u8;
            if percent != shown {
                shown = percent;
                progress(percent);
            }
        })
        .map_err(|failure| match failure {
            Failure::Network => tr(DOWNLOAD),
            Failure::TooLarge => tr(CORRUPT),
        })?;
        match reply.status {
            200 => {
                let valid = reply.body.len() == release.size && hash(&reply.body) == release.digest;
                return valid
                    .then_some(reply.body)
                    .ok_or_else(|| tr(CORRUPT).into());
            }
            301 | 302 | 303 | 307 | 308 => {
                (host, path) = reply
                    .location
                    .as_deref()
                    .and_then(redirect)
                    .ok_or_else(|| tr(DOWNLOAD))?;
            }
            _ => break,
        }
    }
    Err(tr(DOWNLOAD).into())
}
fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(body: &[u8]) -> Release {
        Release {
            version: "0.14.0".into(),
            size: body.len(),
            digest: hash(body),
        }
    }
    fn published(tag: &str) -> Value {
        json!({"tag_name": tag, "draft": false, "prerelease": false, "assets": [
            {"name": "autre.txt", "size": 1},
            {"name": system::ASSET, "size": 4, "digest": format!("sha256:{}", hash(b"abcd"))},
        ]})
    }
    fn parse(json: &Value) -> Option<Option<Release>> {
        parse_release(json.to_string().as_bytes(), "0.13.2")
    }
    fn reply(status: u32, body: &[u8], location: Option<&str>) -> Result<Reply, Failure> {
        Ok(Reply {
            status,
            body: body.into(),
            retry_after: None,
            location: location.map(Into::into),
        })
    }

    #[test]
    fn only_newer_strict_versions_are_offered() {
        for tag in ["v0.13.3", "v0.14.0", "v0.100.0", "v1.0.0"] {
            assert_eq!(parse(&published(tag)).unwrap().unwrap().version, tag[1..]);
        }
        for tag in ["v0.13.2", "v0.13.1", "v0.9.9", "v0.2.100"] {
            assert_eq!(parse(&published(tag)), Some(None));
        }
        for tag in [
            "1.0.0",
            "v1.0",
            "v1.0.0.0",
            "v1.0.0-beta",
            "v+1.0.0",
            "v01.0.0",
            "v1.0.",
            "V1.0.0",
            "v1.0.0/..",
            "v1.0.99999999999",
            "",
        ] {
            assert_eq!(parse(&published(tag)), None, "{tag}");
        }
        assert!(parse_version(env!("CARGO_PKG_VERSION")).is_some());
    }
    #[test]
    fn incomplete_releases_are_refused() {
        assert_eq!(parse_release(b"{", "0.13.2"), None);
        for key in ["tag_name", "draft", "prerelease", "assets"] {
            let mut json = published("v0.14.0");
            json.as_object_mut().unwrap().remove(key);
            assert_eq!(parse(&json), None, "{key}");
        }
        for key in ["draft", "prerelease"] {
            let mut json = published("v0.14.0");
            json[key] = true.into();
            assert_eq!(parse(&json), None, "{key}");
        }
        for (key, value) in [
            ("name", json!("ailleurs.zip")),
            ("size", json!(0)),
            ("size", json!(MAX_SIZE + 1)),
            ("digest", Value::Null),
            ("digest", json!("sha256:abcd")),
            ("digest", json!(format!("sha512:{}", hash(b"abcd")))),
            ("digest", json!(format!("sha256:{}", "g".repeat(64)))),
        ] {
            let mut json = published("v0.14.0");
            json["assets"][1][key] = value.clone();
            assert_eq!(parse(&json), None, "{key} {value}");
        }
    }
    #[test]
    fn redirects_stay_on_github() {
        assert_eq!(
            redirect("https://release-assets.githubusercontent.com/a/b?c=d%20e"),
            Some((
                "release-assets.githubusercontent.com".into(),
                "/a/b?c=d%20e".into()
            ))
        );
        assert!(redirect("https://github.com/a").is_some());
        for location in [
            "http://github.com/a",
            "https://github.com",
            "https://github.com:443/a",
            "https://moi@github.com/a",
            "https://github.com.exemple.fr/a",
            "https://github.com@exemple.fr/a",
            "https://exemple.fr/github.com/a",
            "https://api.github.com/a",
            "https://githubusercontent.com/a",
            "https://.githubusercontent.com/a",
            "https://fauxgithubusercontent.com/a",
            "https://exemple.fr?.githubusercontent.com/a",
            "https://exemple.fr\\.githubusercontent.com/a",
            "https://github.com/a\r\nb",
            "/a",
        ] {
            assert_eq!(redirect(location), None, "{location}");
        }
    }
    #[test]
    fn download_follows_redirects_and_checks_the_file() {
        let body = [7u8; 400];
        let good = release(&body);
        let mut hosts = Vec::new();
        let mut percents = Vec::new();
        let file = download(
            &good,
            |host, path, max, progress| {
                hosts.push(host.to_owned());
                assert_eq!(max, 400);
                if hosts.len() == 1 {
                    let end = format!("/releases/download/v0.14.0/{}", system::ASSET);
                    assert!(path.ends_with(&end));
                    return reply(302, b"", Some("https://objects.githubusercontent.com/f"));
                }
                [100, 101, 200, 400].into_iter().for_each(progress);
                reply(200, &body, None)
            },
            |p| percents.push(p),
        );
        assert_eq!(file.unwrap(), body);
        assert_eq!(hosts, ["github.com", "objects.githubusercontent.com"]);
        assert_eq!(percents, [25, 50, 100]);

        // Mauvais contenu, mauvaise taille.
        for bad in [&[8u8; 400][..], &body[..399]] {
            let result = download(&good, |_, _, _, _| reply(200, bad, None), |_| {});
            assert_eq!(result, Err(CORRUPT.into()));
        }
        // Hôte refusé : jamais contacté. Redirections sans fin : quatre requêtes.
        for (location, expected) in [("https://exemple.fr/f", 1), ("https://github.com/f", 4)] {
            let mut requests = 0;
            let result = download(
                &good,
                |_, _, _, _| {
                    requests += 1;
                    reply(302, b"", Some(location))
                },
                |_| {},
            );
            assert_eq!(result, Err(DOWNLOAD.into()));
            assert_eq!(requests, expected);
        }
    }
    #[test]
    fn failures_keep_the_version_and_automatic_ones_are_silent() {
        let mut u = Updater::default();
        let send = |u: &mut Updater, event| {
            let (tx, rx) = channel();
            tx.send(event).unwrap();
            u.events = Some(rx);
            u.tick(false)
        };
        u.install();
        assert_eq!(u.status, Status::Idle);
        assert!(!send(&mut u, Event::Checked(Err("x".into()))));
        assert_eq!(u.status, Status::Idle);
        let hourly = |u: &Updater| {
            let wait = u.next.unwrap() - Instant::now();
            wait > HOURLY / 2 && wait <= HOURLY
        };
        assert!(hourly(&u));

        assert!(send(&mut u, Event::Checked(Ok(Some(release(b"abcd"))))));
        assert_eq!(
            (&u.status, u.version.as_str()),
            (&Status::Available, "0.14.0")
        );
        assert!(hourly(&u));

        u.status = Status::Checking;
        assert!(send(&mut u, Event::Checked(Err("x".into()))));
        assert_eq!(u.status, Status::Failed("x".into()));
        assert!(u.offered());

        // Thread interrompu pendant le téléchargement.
        u.status = Status::Downloading(3);
        u.events = Some(channel().1);
        assert!(u.tick(false));
        assert_eq!(u.status, Status::Failed(DOWNLOAD.into()));
        assert!(u.offered() && u.release.is_some() && !u.take_quit());

        u.status = Status::Installing;
        assert!(send(&mut u, Event::Prepared(Ok(()))));
        assert!(u.take_quit() && !u.take_quit());
        // Prêt à fermer : les clics n'ont plus d'effet.
        u.check();
        u.install();
        assert!(u.status == Status::Installing && u.events.is_none());
    }
}
