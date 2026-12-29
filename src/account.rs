//! OAuth Spotify pour application de bureau. PKCE sans secret d'application.
use crate::langue::{a_traduire, est, tr};
use crate::{
    engine, jam,
    platform::{http, secret::protect},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub type Result<T> = std::result::Result<T, String>;
pub const REDIRECT: &str = "http://127.0.0.1:8898/callback";
const NETWORK: &str = a_traduire("Spotify ne répond pas. Vérifie ta connexion.");
pub(crate) const AUTH: &str = a_traduire("Reconnecte ta bibliothèque Spotify.");
pub(crate) const TOKEN: &str = if cfg!(windows) {
    a_traduire("Impossible de protéger la session dans ton profil Windows.")
} else {
    a_traduire("Impossible de protéger la session dans le Trousseau du Mac.")
};
const SCOPES: &str =
    "user-library-read user-library-modify playlist-read-private playlist-read-collaborative playlist-modify-private playlist-modify-public user-read-playback-state user-modify-playback-state";
pub(crate) const READ_ONLY: &str =
    a_traduire("Reconnecte ta bibliothèque Spotify pour ajouter ou retirer des titres likés.");
pub(crate) const EDIT_LIST: &str =
    a_traduire("Reconnecte ta bibliothèque et choisis une playlist que tu peux modifier.");
pub(crate) const HTTP: &str = a_traduire("Spotify a répondu avec une erreur {code}.");

pub fn session_path() -> std::path::PathBuf {
    engine::home().join(if cfg!(windows) {
        "bibliotheque.dpapi"
    } else {
        "bibliotheque.trousseau"
    })
}
fn parse_saved(bytes: &[u8]) -> Result<(String, String, bool)> {
    // Les premières versions enregistraient seulement le Client ID et le jeton.
    let saved: (String, String, bool) = serde_json::from_slice(bytes)
        .or_else(|_| {
            serde_json::from_slice::<(String, String)>(bytes).map(|(id, token)| (id, token, false))
        })
        .map_err(|_| tr(AUTH))?;
    if !valid_id(&saved.0) || saved.1.is_empty() {
        return Err(tr(AUTH).into());
    }
    Ok(saved)
}
fn read_saved() -> Result<(String, String, bool)> {
    let bytes = fs::read(session_path()).map_err(|_| tr(AUTH))?;
    parse_saved(&protect(&bytes, false)?)
}
pub fn saved_id() -> Option<String> {
    read_saved().ok().map(|(id, _, _)| id)
}
fn form(fields: &[(&str, &str)]) -> String {
    form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish()
}
pub fn valid_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn nonce() -> Result<String> {
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|_| tr("Erreur du générateur système."))?;
    Ok(B64.encode(random))
}
fn parse_callback(input: &str, state: &str, port: u16) -> Option<Result<String>> {
    let mut lines = input.lines();
    let query = lines
        .next()?
        .strip_prefix("GET /callback?")?
        .split_once(' ')?
        .0;
    let host = format!("127.0.0.1:{port}");
    if !lines.any(|l| {
        l.split_once(':')
            .is_some_and(|(k, v)| k.eq_ignore_ascii_case("host") && v.trim() == host)
    }) {
        return None;
    }
    let params: std::collections::HashMap<_, _> =
        form_urlencoded::parse(query.as_bytes()).collect();
    if params.get("state")?.as_ref() != state {
        return None;
    }
    Some(
        params
            .get("code")
            .filter(|c| !c.is_empty())
            .map(|v| v.to_string())
            .ok_or_else(|| tr("Autorisation annulée sur Spotify.").into()),
    )
}
const CANCELLED: &str = a_traduire("Connexion annulée. Tu peux reprendre avec le même Client ID.");
fn authorize(client: &str, active: &impl Fn() -> bool) -> Result<Value> {
    if !active() {
        return Err(tr(CANCELLED).into());
    }
    let listener = TcpListener::bind(("127.0.0.1", 8898))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
        .map_err(|_| tr("Impossible d’ouvrir le retour local Spotify."))?;
    listener.set_nonblocking(true).map_err(|_| tr(NETWORK))?;
    let port = listener.local_addr().map_err(|_| tr(NETWORK))?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let verifier = nonce()?;
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let state = nonce()?;
    let params = form(&[
        ("client_id", client),
        ("response_type", "code"),
        ("redirect_uri", &redirect),
        ("state", &state),
        ("scope", SCOPES),
        ("code_challenge_method", "S256"),
        ("code_challenge", &challenge),
    ]);
    if !jam::open(&format!("https://accounts.spotify.com/authorize?{params}")) {
        return Err(tr("Impossible d’ouvrir le navigateur.").into());
    }
    let start = Instant::now();
    loop {
        if !active() {
            return Err(tr(CANCELLED).into());
        }
        if start.elapsed() > Duration::from_secs(180) {
            return Err(tr("Délai dépassé. Vérifie la Redirect URI puis réessaie.").into());
        }
        let Ok((mut conn, addr)) = listener.accept() else {
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        if !addr.ip().is_loopback() {
            continue;
        }
        let _ = conn.set_read_timeout(Some(Duration::from_millis(1000)));
        let _ = conn.set_write_timeout(Some(Duration::from_secs(1)));
        let mut buf = [0; 12288];
        let mut n = 0;
        while n < buf.len() && !buf[..n].windows(4).any(|s| s == b"\r\n\r\n") {
            match conn.read(&mut buf[n..]) {
                Ok(0) | Err(_) => break,
                Ok(count) => n += count,
            }
        }
        let Some(result) = parse_callback(&String::from_utf8_lossy(&buf[..n]), &state, port) else {
            let _ = conn.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n");
            continue;
        };
        let outcome = if result.is_ok() && active() {
            tr("Autorisation reçue")
        } else {
            tr("Connexion annulée")
        };
        let lang = crate::langue::actuelle().code();
        let help = tr("Tu peux fermer cet onglet. Reviens dans Spotilight pour vérifier la connexion à ta bibliothèque.");
        let response = format!(r#"HTTP/1.1 200 OK
Content-Type: text/html; charset=utf-8
Cache-Control: no-store
Referrer-Policy: no-referrer
Connection: close

<!doctype html><html lang="{lang}"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Spotilight · {outcome}</title>
<style>body{{margin:0;display:grid;place-items:center;min-height:100vh;background:#101010;color:#fafafa;font:16px/1.6 system-ui}}main{{max-width:28rem;padding:2rem}}b{{color:#1ed760}}h1{{line-height:1.15}}p{{color:#ccc}}</style>
<main><b>Spotilight</b><h1>{outcome}</h1><p>{help}</p></main></html>"#).replace('\n', "\r\n");
        let _ = conn.write_all(response.as_bytes());
        drop(conn);
        if !active() {
            return Err(tr(CANCELLED).into());
        }
        let code = result?;
        return exchange(&[
            ("client_id", client),
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
        ]);
    }
}
fn exchange(fields: &[(&str, &str)]) -> Result<Value> {
    let (status, data, _) = request(
        "accounts.spotify.com",
        "POST",
        "/api/token",
        "",
        &form(fields),
    )?;
    if status == 200 {
        Ok(data)
    } else {
        Err(tr("Connexion refusée. Vérifie le Client ID et l’URI de redirection.").into())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Post,
    Put,
    Delete,
}
impl Method {
    fn name(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }
}
fn library_grant(data: &Value, previous: bool) -> bool {
    data["scope"].as_str().map_or(previous, |scope| {
        scope
            .split_ascii_whitespace()
            .any(|s| s == "user-library-modify")
    })
}
// Ne conserver ni les URL ni les données du compte dans les statistiques.
#[derive(Default)]
struct ApiStats {
    calls: u64,
    burst: Option<Instant>,
    quota: Option<Instant>,
}
static STATS: std::sync::LazyLock<std::sync::Mutex<ApiStats>> =
    std::sync::LazyLock::new(Default::default);

impl ApiStats {
    fn sent(&mut self, host: &str) {
        if host == "api.spotify.com" {
            self.calls += 1;
        }
    }

    fn snapshot(&self, now: Instant) -> (u64, u64, u64) {
        let remaining = |until: Option<Instant>| {
            until.map_or(0, |t| {
                let d = t.saturating_duration_since(now);
                d.as_secs() + u64::from(d.subsec_nanos() != 0)
            })
        };
        (self.calls, remaining(self.burst), remaining(self.quota))
    }
}

pub fn api_stats() -> (u64, u64, u64) {
    STATS.lock().unwrap().snapshot(Instant::now())
}

pub fn api_stats_changed() -> bool {
    thread_local! {
        static LAST: std::cell::Cell<(u64, u64, u64)> = const { std::cell::Cell::new((0, 0, 0)) };
    }
    let current = api_stats();
    LAST.with(|last| last.replace(current) != current)
}

#[derive(Default)]
struct Limits {
    burst: Option<Instant>,
    quotas: std::collections::HashMap<String, Instant>,
}
const SAVED_TRACKS: &str = "/v1/me/tracks";

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Limits {
    fn restore_likes(&mut self, file: &std::path::Path, wall: u64, now: Instant) {
        let Some(deadline) = fs::read_to_string(file)
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
        else {
            return;
        };
        let left = deadline.saturating_sub(wall);
        if (1..=u32::MAX as u64).contains(&left) {
            self.quotas
                .insert(SAVED_TRACKS.into(), now + Duration::from_secs(left));
        }
    }

    fn check(&mut self, path: &str, now: Instant) -> Result<()> {
        self.quotas.retain(|_, until| *until > now);
        let route = path.split('?').next().unwrap_or(path);
        let quota = self.quotas.get(route).copied();
        let Some(until) = quota.max(self.burst).filter(|t| *t > now) else {
            return Ok(());
        };
        let label = if quota.is_some() {
            tr("quota de cette fonction épuisé")
        } else {
            tr("trop de requêtes")
        };
        let seconds = (until - now).as_millis().div_ceil(1000);
        let delay = if seconds >= 3600 {
            trf!(
                "{h} h {min} min {s} s",
                h = seconds / 3600,
                min = format!("{:02}", seconds / 60 % 60),
                s = format!("{:02}", seconds % 60)
            )
        } else if seconds >= 120 {
            trf!("{n} min", n = seconds.div_ceil(60))
        } else {
            trf!("{n} s", n = seconds)
        };
        Err(trf!(
            "Limite Spotify · {label}. Réessaie dans {delay}.",
            label = label,
            delay = delay
        ))
    }
    fn block(
        &mut self,
        path: &str,
        data: &Value,
        delay: Option<u32>,
        now: Instant,
    ) -> Result<Value> {
        let quota = data["error"]["reason"] == "QUOTA_EXCEEDED";
        // A missing Retry-After on a library quota must not cause a retry
        // every time the local poll runs.
        let default_delay = if quota && path.split('?').next() == Some(SAVED_TRACKS) {
            900
        } else {
            30
        };
        let until = now + Duration::from_secs(delay.unwrap_or(default_delay).max(1).into());
        if quota {
            self.quotas
                .insert(path.split('?').next().unwrap_or(path).to_owned(), until);
        } else {
            self.burst = Some(until);
        }
        self.check(path, now)?;
        Err(tr("Limite Spotify atteinte.").into())
    }
}
#[derive(Default)]
pub struct Session {
    limits: Limits,
    client: String,
    refresh: String,
    access: String,
    expires: Option<Instant>,
    can_modify: bool,
}
impl Session {
    // Keep only the expiry time, scoped to this Web API application.
    fn likes_deadline_file(&self) -> std::path::PathBuf {
        let key = B64.encode(Sha256::digest(self.client.as_bytes()));
        engine::home().join(format!("likes-retry-{key}.txt"))
    }
    fn restore_likes_limit(&mut self) {
        self.limits
            .restore_likes(&self.likes_deadline_file(), unix_seconds(), Instant::now());
        self.publish_limits();
    }
    pub(crate) fn likes_limited_until(&self) -> Option<Instant> {
        self.limits
            .quotas
            .get(SAVED_TRACKS)
            .copied()
            .into_iter()
            .chain(self.limits.burst)
            .max()
            .filter(|t| *t > Instant::now())
    }
    pub fn login(&mut self, client: String, active: impl Fn() -> bool) -> Result<()> {
        if !valid_id(&client) {
            return Err(tr("Copie uniquement le Client ID de ton application Web API.").into());
        }
        let data = authorize(&client, &active)?;
        if !active() {
            return Err(tr(CANCELLED).into());
        }
        let mut account = Self {
            client,
            ..Default::default()
        };
        account.set_tokens(data)?;
        *self = account;
        self.restore_likes_limit();
        Ok(())
    }
    fn publish_limits(&self) {
        let mut stats = STATS.lock().unwrap();
        stats.burst = self.limits.burst;
        stats.quota = self.limits.quotas.values().copied().max();
    }
    fn set_tokens(&mut self, data: Value) -> Result<()> {
        let can_modify = library_grant(&data, self.can_modify);
        self.access = data["access_token"]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or(tr(AUTH))?
            .into();
        self.expires = Some(
            Instant::now()
                + Duration::from_secs(
                    data["expires_in"].as_u64().unwrap_or(3600).clamp(60, 86400) - 45,
                ),
        );
        let token = data["refresh_token"].as_str().filter(|v| !v.is_empty());
        if let Some(token) = token {
            self.refresh = token.into();
        }
        if self.refresh.is_empty() {
            return Err(tr(AUTH).into());
        }
        let changed = can_modify != self.can_modify;
        // Respecter les droits réellement accordés même si la sauvegarde échoue.
        self.can_modify = can_modify;
        if token.is_some() || changed {
            let saved = protect(
                json!([self.client, self.refresh, can_modify])
                    .to_string()
                    .as_bytes(),
                true,
            )?;
            fs::create_dir_all(engine::home()).map_err(|_| tr(TOKEN))?;
            fs::write(session_path(), saved).map_err(|_| tr(TOKEN))?;
        }
        Ok(())
    }
    fn renew(&mut self) -> Result<()> {
        let tokens = exchange(&[
            ("grant_type", "refresh_token"),
            ("client_id", &self.client),
            ("refresh_token", &self.refresh),
        ])
        .map_err(|e| {
            if est(&e, NETWORK) {
                e
            } else {
                tr(AUTH).to_owned()
            }
        })?;
        // An OAuth token rotation is still the same account. Only a
        // successful renewal may move the library to the new credential file.
        let previous = fs::read(session_path()).ok();
        self.set_tokens(tokens)?;
        if let (Some(old), Ok(new)) = (previous, fs::read(session_path())) {
            if old != new {
                crate::catalog::renew_cache(&old, &new);
            }
        }
        Ok(())
    }
    pub fn get(&mut self, path: &str) -> Result<Value> {
        self.api(Method::Get, path)
    }
    fn check_grant(&self, method: Method) -> Result<()> {
        if method != Method::Get && !self.can_modify {
            return Err(tr(READ_ONLY).into());
        }
        Ok(())
    }
    pub(crate) fn api(&mut self, method: Method, path: &str) -> Result<Value> {
        self.call(method, path, "", false)
    }
    pub(crate) fn add_to_list(&mut self, id: &str, uri: &str) -> Result<()> {
        if id.len() != 22
            || !id.bytes().all(|b| b.is_ascii_alphanumeric())
            || !uri.starts_with("spotify:track:")
            || crate::player::spotify_uri(uri).as_deref() != Some(uri)
        {
            return Err(tr("Titre ou playlist invalide.").into());
        }
        self.call(
            Method::Post,
            &format!("/v1/playlists/{id}/items"),
            &json!({"uris":[uri]}).to_string(),
            false,
        )
        .map(|_| ())
    }
    pub(crate) fn playback(&mut self, method: Method, path: &str, body: &str) -> Result<Value> {
        self.call(method, path, body, true)
    }
    fn call(&mut self, method: Method, path: &str, body: &str, playback: bool) -> Result<Value> {
        if self.refresh.is_empty() {
            (self.client, self.refresh, self.can_modify) = read_saved()?;
            self.restore_likes_limit();
        }
        self.limits.check(path, Instant::now())?;
        let check = |s: &Self| {
            if playback || (method == Method::Post && path.starts_with("/v1/playlists/")) {
                Ok(())
            } else {
                s.check_grant(method)
            }
        };
        check(self)?;
        if self.expires.is_none_or(|t| t <= Instant::now()) {
            self.renew()?;
            check(self)?;
        }
        let mut pair = request("api.spotify.com", method.name(), path, &self.access, body)?;
        if pair.0 == 401 {
            self.renew()?;
            check(self)?;
            pair = request("api.spotify.com", method.name(), path, &self.access, body)?;
        }
        match pair.0 {
            200 | 201 => Ok(pair.1),
            403 if method == Method::Post && path.starts_with("/v1/playlists/") => {
                Err(tr(EDIT_LIST).into())
            }
            204 if playback => Ok(Value::Null),
            403 if playback && pair.1["error"]["reason"].is_string() => {
                Err(tr("Commande refusée par cet appareil.").into())
            }
            403 if playback => Err(tr(crate::connect::GRANT).into()),
            404 if playback => Err(tr("Appareil indisponible. Actualise la liste.").into()),
            204 if method != Method::Get => Ok(Value::Null),
            401 => Err(tr(AUTH).into()),
            403 if method != Method::Get => Err(tr(READ_ONLY).into()),
            403 => {
                Err(tr("Spotify refuse l’accès. Vérifie le compte et les autorisations.").into())
            }
            404 => Err(tr(
                "Spotify ne donne pas accès à ces titres. Essaie la lecture de la playlist.",
            )
            .into()),
            429 => {
                let result = self.limits.block(path, &pair.1, pair.2, Instant::now());
                if path.split('?').next() == Some(SAVED_TRACKS)
                    && pair.1["error"]["reason"] == "QUOTA_EXCEEDED"
                {
                    if let Some(seconds) = pair.2 {
                        // Round up to avoid retrying in the last fractional second.
                        let deadline = unix_seconds() + u64::from(seconds.max(1)) + 1;
                        let _ = fs::write(self.likes_deadline_file(), deadline.to_string());
                    }
                }
                self.publish_limits();
                result
            }
            _ => Err(trf!(HTTP, code = pair.0)),
        }
    }
}

pub(crate) fn lrclib_get(path: &str) -> Result<(u32, Value)> {
    request("lrclib.net", "GET", path, "", "").map(|(code, body, _)| (code, body))
}
// WinHTTP's numeric conversion can fail even with a valid decimal Retry-After.
pub(crate) fn parse_retry_after(header: &[u16]) -> Option<u32> {
    let text = String::from_utf16(header).ok()?;
    let digits = text.trim_end_matches('\0').trim();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn request(
    host: &str,
    method: &str,
    path: &str,
    token: &str,
    post: &str,
) -> Result<(u32, Value, Option<u32>)> {
    let headers = if token.is_empty() {
        "Content-Type: application/x-www-form-urlencoded\r\n".to_string()
    } else {
        format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n")
    };
    let reply = http::request(host, method, path, &headers, post, || {
        STATS.lock().unwrap().sent(host)
    })
    .map_err(|e| match e {
        http::Failure::Network => tr(NETWORK),
        http::Failure::TooLarge => tr("Réponse Spotify trop grande."),
    })?;
    let retry = if reply.status == 429 && host == "api.spotify.com" {
        reply.retry_after.as_deref().and_then(parse_retry_after)
    } else {
        None
    };
    Ok((
        reply.status,
        serde_json::from_slice(&reply.body).unwrap_or_default(),
        retry,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn likes_deadline_survives_restart_and_expires() {
        let file =
            std::env::temp_dir().join(format!("sillage-quota-{}.txt", getrandom::u64().unwrap()));
        fs::write(&file, "58968").unwrap();
        let now = Instant::now();
        let mut limits = Limits::default();
        limits.restore_likes(&file, 1000, now);
        fs::remove_file(file).unwrap();
        assert!(limits
            .check("/v1/me/tracks?offset=10", now)
            .unwrap_err()
            .contains("16 h 06 min 08 s"));
        assert!(limits.check("/v1/search", now).is_ok());
        assert!(limits
            .check(SAVED_TRACKS, now + Duration::from_secs(57967))
            .is_err());
        assert!(limits
            .check(SAVED_TRACKS, now + Duration::from_secs(57968))
            .is_ok());
    }

    #[test]
    fn invalid_retry_headers_dont_create_false_deadlines() {
        let parse = |text: &str| parse_retry_after(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(parse(" 86400\0"), Some(86400));
        assert_eq!(parse("0"), Some(0));
        for text in ["", "-1", "3.5", "4294967296", "5 min"] {
            assert_eq!(parse(text), None);
        }
    }
    #[test]
    fn api_stats_count_sends_and_round_delays_up_to_expiry() {
        let now = Instant::now();
        let mut stats = ApiStats {
            burst: Some(now + Duration::from_millis(1500)),
            quota: Some(now + Duration::from_secs(60)),
            ..Default::default()
        };
        for host in [
            "accounts.spotify.com",
            "i.scdn.co",
            "lrclib.net",
            "api.spotify.com",
            "api.spotify.com",
        ] {
            stats.sent(host);
        }
        assert_eq!(stats.snapshot(now), (2, 2, 60));
        assert_eq!(
            stats.snapshot(now + Duration::from_millis(1499)),
            (2, 1, 59)
        );
        assert_eq!(
            stats.snapshot(now + Duration::from_millis(1500)),
            (2, 0, 59)
        );
        assert_eq!(stats.snapshot(now + Duration::from_secs(60)), (2, 0, 0));
    }
    #[test]
    fn existing_sessions_stay_read_only_until_authorized() {
        let id = "11111111111111111111111111111111";
        let (_, _, can_modify) =
            parse_saved(json!([id, "example"]).to_string().as_bytes()).unwrap();
        let legacy = Session {
            can_modify,
            ..Default::default()
        };
        assert!(legacy.check_grant(Method::Get).is_ok());
        assert_eq!(legacy.check_grant(Method::Put).unwrap_err(), READ_ONLY);
        assert_eq!(legacy.check_grant(Method::Delete).unwrap_err(), READ_ONLY);
        let (client, _, can_modify) =
            parse_saved(json!([id, "example", true]).to_string().as_bytes()).unwrap();
        assert_eq!(id, client);
        assert!(can_modify);
        assert!(library_grant(&json!({"scope":SCOPES}), false));
        assert!(library_grant(&json!({}), true));
        assert!(!library_grant(&json!({"scope":"user-library-read"}), true));
        assert!(!library_grant(
            &json!({"scope":"user-library-modify-extra"}),
            false
        ));
    }
    #[test]
    fn callbacks() {
        let line = "GET /callback?code=z%2B1&state=nonce HTTP/1.1\r\nHost: 127.0.0.1:8898\r\n\r\n";
        assert_eq!(parse_callback(line, "nonce", 8898).unwrap().unwrap(), "z+1");
        assert!(parse_callback(line, "wrong", 8898).is_none());
        assert!(parse_callback(line, "nonce", 9999).is_none());
        assert!(
            parse_callback(&line.replace("code=", "error="), "nonce", 8898)
                .unwrap()
                .is_err()
        );
    }
    #[test]
    fn local_protection() {
        let data = protect(b"example", true).unwrap();
        assert_ne!(data, b"example");
        assert_eq!(protect(&data, false).unwrap(), b"example");
    }
}

#[test]
fn likes_cooldown_only_applies_to_the_relevant_route_or_a_global_limit() {
    let mut s = Session::default();
    let now = Instant::now();
    let quota = json!({"error":{"reason":"QUOTA_EXCEEDED"}});
    let _ = s.limits.block("/v1/search", &quota, Some(3600), now);
    assert_eq!(s.likes_limited_until(), None);
    let _ = s.limits.block("/v1/me/tracks?limit=50", &quota, None, now);
    assert_eq!(
        s.likes_limited_until(),
        Some(now + Duration::from_secs(900))
    );
    let _ = s
        .limits
        .block("/v1/me/tracks?limit=50", &quota, Some(120), now);
    assert_eq!(
        s.likes_limited_until(),
        Some(now + Duration::from_secs(120))
    );
    let _ = s.limits.block("/v1/me", &Value::Null, Some(180), now);
    assert_eq!(
        s.likes_limited_until(),
        Some(now + Duration::from_secs(180))
    );
}

#[test]
fn retry_after_blocks_bursts_and_scopes_quota_by_route() {
    let now = Instant::now();
    let mut limits = Limits::default();
    let err = limits
        .block("/v1/me", &Value::Null, Some(12), now)
        .unwrap_err();
    assert!(err.contains("12 s"));
    assert!(limits
        .check("/v1/search", now + Duration::from_secs(11))
        .is_err());
    let later = now + Duration::from_secs(12);
    assert!(limits.check("/v1/search", later).is_ok());
    assert!(limits
        .block(
            "/v1/search?q=abc",
            &json!({"error":{"reason":"QUOTA_EXCEEDED"}}),
            Some(3600),
            later
        )
        .unwrap_err()
        .contains("quota"));
    assert!(limits.check("/v1/search?q=xyz", later).is_err());
    assert!(limits.check("/v1/me", later).is_ok());
    assert!(limits
        .check("/v1/search", later + Duration::from_secs(3600))
        .is_ok());
}
#[test]
#[ignore = "Vérification manuelle des métadonnées d'une playlist, sans lecture"]
fn verify_playlist_metadata() {
    let uri = crate::player::spotify_uri(&std::env::var("SILLAGE_TEST_PLAYLIST").unwrap()).unwrap();
    let id = uri.strip_prefix("spotify:playlist:").unwrap();
    let mut session = Session::default();
    match session.get(&format!(
        "/v1/playlists/{id}?fields=id,owner(id),items(total)"
    )) {
        Ok(v) => println!(
            "playlist found={} spotify_owner={} total={}",
            v["id"] == id,
            v["owner"]["id"] == "spotify",
            v["items"]["total"]
        ),
        Err(e) => {
            println!("details: {e}");
            return;
        }
    }
    match session.get(&format!(
        "/v1/playlists/{id}/items?limit=1&fields=total,items(item(id))"
    )) {
        Ok(v) => println!(
            "total={} first_item_available={}",
            v["total"],
            v["items"][0]["item"]["id"].is_string()
        ),
        Err(e) => println!("items: {e}"),
    }
}
