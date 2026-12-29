//! Passage à Spotify Desktop par ses liens officiels et l'API d'accessibilité.
use super::cf::{Cf, Ref};
use crate::jam::{status, ACTIVE, CONNECT, CREATE, MANUAL, START};
use crate::langue::{a_traduire, tr};
use objc2_app_kit::{NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{ns_string, NSArray, NSString, NSURL};
use std::{
    ffi::c_void,
    ptr::null,
    thread,
    time::{Duration, Instant},
};

const SPOTIFY: &str = "com.spotify.client";
const TRUST: &str = a_traduire("Autorise Spotilight dans Réglages Système → Confidentialité et sécurité → Accessibilité, puis réessaie.");

/// Ouvre un lien avec l'application choisie par le système.
pub fn open(url: &str) -> bool {
    NSURL::URLWithString(&NSString::from_str(url))
        .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
}
/// Ouvre le lien dans Spotify lui-même, sans passer par le gestionnaire configurable.
pub fn launch(target: &str) -> bool {
    let space = NSWorkspace::sharedWorkspace();
    let app = space.URLForApplicationWithBundleIdentifier(ns_string!("com.spotify.client"));
    let (Some(app), Some(url)) = (app, NSURL::URLWithString(&NSString::from_str(target))) else {
        return false;
    };
    space.openURLs_withApplicationAtURL_configuration_completionHandler(
        &NSArray::from_retained_slice(&[url]),
        &app,
        &NSWorkspaceOpenConfiguration::configuration(),
        None,
    );
    true
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrustedWithOptions(options: Ref) -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> Ref;
    fn AXUIElementSetMessagingTimeout(e: Ref, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(e: Ref, name: Ref, out: *mut Ref) -> i32;
    fn AXUIElementSetAttributeValue(e: Ref, name: Ref, value: Ref) -> i32;
    fn AXUIElementPerformAction(e: Ref, name: Ref) -> i32;
    fn AXUIElementGetTypeID() -> usize;
    fn AXValueGetValue(v: Ref, kind: u32, out: *mut c_void) -> u8;
    fn AXValueGetTypeID() -> usize;
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFGetTypeID(v: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
    static kCFBooleanTrue: Ref;
    static kCFBooleanFalse: Ref;
}

fn get(e: &Cf, name: &str) -> Option<Cf> {
    let name = Cf::string(name)?;
    let mut out = null();
    let status = unsafe { AXUIElementCopyAttributeValue(e.get(), name.get(), &mut out) };
    Cf::own(out).filter(|_| status == 0)
}
fn is(v: &Cf, kind: usize) -> bool {
    unsafe { CFGetTypeID(v.get()) == kind }
}
fn string(e: &Cf, name: &str) -> Option<String> {
    get(e, name)
        .filter(|v| is(v, unsafe { CFStringGetTypeID() }))?
        .text()
        .filter(|s| !s.is_empty())
}
fn element(e: &Cf, name: &str) -> Option<Cf> {
    get(e, name).filter(|v| is(v, unsafe { AXUIElementGetTypeID() }))
}
fn children(e: &Cf) -> Vec<Cf> {
    let Some(list) = get(e, "AXChildren").filter(|v| is(v, unsafe { CFArrayGetTypeID() })) else {
        return Vec::new();
    };
    unsafe {
        (0..CFArrayGetCount(list.get()))
            .filter_map(|i| Cf::retain(CFArrayGetValueAtIndex(list.get(), i)))
            .collect()
    }
}
fn act(e: &Cf, action: &str) -> bool {
    Cf::string(action).is_some_and(|a| unsafe { AXUIElementPerformAction(e.get(), a.get()) == 0 })
}
fn pair(e: &Cf, name: &str, kind: u32) -> Option<[f64; 2]> {
    let v = get(e, name).filter(|v| is(v, unsafe { AXValueGetTypeID() }))?;
    let mut out = [0f64; 2];
    (unsafe { AXValueGetValue(v.get(), kind, out.as_mut_ptr().cast()) } != 0).then_some(out)
}
fn frame(e: &Cf) -> Option<[f64; 4]> {
    let ([x, y], [w, h]) = (pair(e, "AXPosition", 1)?, pair(e, "AXSize", 2)?);
    Some([x, y, x + w, y + h])
}
fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0].max(b[0]) + 1. < a[2].min(b[2]) && a[1].max(b[1]) + 1. < a[3].min(b[3])
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Button,
    Text,
    Link,
}
fn kind(role: &str) -> Option<Kind> {
    match role {
        "AXButton" | "AXMenuItem" | "AXMenuButton" | "AXPopUpButton" => Some(Kind::Button),
        "AXStaticText" => Some(Kind::Text),
        "AXLink" => Some(Kind::Link),
        _ => None,
    }
}
struct Node {
    e: Cf,
    kind: Kind,
    names: Vec<String>,
}
struct Spotify {
    pid: i32,
    app: Cf,
}
impl Drop for Spotify {
    fn drop(&mut self) {
        self.expose(false);
    }
}
impl Spotify {
    fn attach(pid: i32) -> Option<Self> {
        let app = Cf::own(unsafe { AXUIElementCreateApplication(pid) })?;
        unsafe { AXUIElementSetMessagingTimeout(app.get(), 1.) };
        let s = Self { pid, app };
        s.expose(true);
        Some(s)
    }
    /// L'interface Web de Spotify ne décrit ses contrôles que sur demande.
    fn expose(&self, on: bool) {
        if let Some(name) = Cf::string("AXEnhancedUserInterface") {
            unsafe {
                let v = if on { kCFBooleanTrue } else { kCFBooleanFalse };
                AXUIElementSetAttributeValue(self.app.get(), name.get(), v);
            }
        }
    }
    /// Contrôles nommés, actifs et visibles de la fenêtre au premier plan.
    fn nodes(&self) -> Vec<Node> {
        let start = Instant::now();
        let Some(window) = element(&self.app, "AXFocusedWindow") else {
            return Vec::new();
        };
        let Some(area) = frame(&window) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut stack = vec![window];
        let mut seen = 0;
        while let Some(e) = stack.pop() {
            seen += 1;
            if seen > 20_000 || start.elapsed() > Duration::from_secs(4) {
                break;
            }
            if let Some(kind) = string(&e, "AXRole").as_deref().and_then(kind) {
                let names: Vec<_> = ["AXTitle", "AXDescription", "AXValue"]
                    .iter()
                    .filter_map(|n| string(&e, n))
                    .collect();
                let enabled =
                    get(&e, "AXEnabled").is_none_or(|v| unsafe { v.get() != kCFBooleanFalse });
                if !names.is_empty() && enabled && frame(&e).is_some_and(|f| overlaps(f, area)) {
                    let e = e.clone();
                    found.push(Node { e, kind, names });
                }
            }
            stack.extend(children(&e));
        }
        found
    }
    fn press(&self, n: &Node) -> bool {
        front() == Some(self.pid) && act(&n.e, "AXPress")
    }
}
fn front() -> Option<i32> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    (app.bundleIdentifier()?.to_string() == SPOTIFY).then(|| app.processIdentifier())
}
fn trusted(ask: bool) -> bool {
    let options = Cf::string("AXTrustedCheckOptionPrompt").and_then(|key| {
        Cf::dictionary(&[(key.get(), unsafe {
            if ask {
                kCFBooleanTrue
            } else {
                kCFBooleanFalse
            }
        })])
    });
    options.is_some_and(|o| unsafe { AXIsProcessTrustedWithOptions(o.get()) != 0 })
}
fn named<'a>(nodes: &'a [Node], kind: Kind, names: &[&str]) -> Option<&'a Node> {
    nodes
        .iter()
        .find(|n| n.kind == kind && n.names.iter().any(|s| names.contains(&s.as_str())))
}
fn active(nodes: &[Node]) -> bool {
    named(nodes, Kind::Button, ACTIVE).is_some()
        || (named(nodes, Kind::Text, &["Dans ce Jam", "In this Jam"]).is_some()
            && named(nodes, Kind::Button, &["Inviter", "Invite"]).is_some())
}

// Seuls les contrôles nommés du client Spotify au premier plan sont éligibles.
// Ne jamais envoyer de touches globales, de clics par coordonnées ni d'invitation.
pub fn start_jam(title: &str) -> &'static str {
    if !trusted(true) {
        return tr(TRUST);
    }
    let start = Instant::now();
    let mut deadline = start + Duration::from_secs(12);
    let mut spotify: Option<Spotify> = None;
    let mut opened_at: Option<Instant> = None;
    let (mut create, mut connect, mut menu, mut sent) = (false, false, false, false);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(450));
        let Some(pid) = front() else {
            if spotify.is_some() {
                break;
            }
            continue;
        };
        if spotify.is_none() {
            spotify = Spotify::attach(pid);
        }
        let Some(s) = spotify.as_ref().filter(|s| s.pid == pid) else {
            break;
        };
        let nodes = s.nodes();
        if active(&nodes) {
            return status(sent, true);
        }
        // Après l'envoi, observation uniquement, même si le menu reste ouvert.
        if sent {
            continue;
        }
        if let Some(n) = named(&nodes, Kind::Button, START) {
            if !s.press(n) {
                return tr(MANUAL);
            }
            sent = true;
            deadline = Instant::now() + Duration::from_secs(5);
            continue;
        }
        if opened_at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            continue;
        }
        if !create && !connect && !menu {
            if let Some(n) = named(&nodes, Kind::Button, CREATE) {
                create = true;
                if s.press(n) {
                    opened_at = Some(Instant::now());
                    continue;
                }
            }
        }
        if !menu && !connect {
            if let Some(n) = named(&nodes, Kind::Button, CONNECT) {
                connect = true;
                if s.press(n) {
                    opened_at = Some(Instant::now());
                    continue;
                }
            }
        }
        // Certaines versions n'affichent la commande que dans le menu du morceau.
        if !menu && !title.is_empty() && start.elapsed() > Duration::from_secs(3) {
            if let Some(n) = named(&nodes, Kind::Link, &[title]) {
                menu = true;
                if front() != Some(pid) {
                    break;
                }
                act(&n.e, "AXShowMenu");
            }
        }
    }
    status(sent, false)
}

/// Commande ⌘, du menu natif de Spotify, reconnue par son raccourci.
pub fn find_audio_preferences() -> bool {
    if !trusted(false) {
        return false;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        thread::sleep(Duration::from_millis(350));
        let Some(pid) = front() else { continue };
        let Some(app) = Cf::own(unsafe { AXUIElementCreateApplication(pid) }) else {
            return false;
        };
        unsafe { AXUIElementSetMessagingTimeout(app.get(), 1.) };
        // Le premier menu est celui de macOS, le suivant celui de Spotify.
        let item = element(&app, "AXMenuBar")
            .and_then(|bar| children(&bar).into_iter().nth(1))
            .and_then(|menu| children(&menu).into_iter().next())
            .and_then(|menu| {
                children(&menu)
                    .into_iter()
                    .find(|i| string(i, "AXMenuItemCmdChar").as_deref() == Some(","))
            });
        if let Some(item) = item {
            return front() == Some(pid) && act(&item, "AXPress");
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_named_controls_inside_the_window_are_eligible() {
        assert_eq!(kind("AXMenuItem"), Some(Kind::Button));
        assert_eq!(kind("AXTextField"), None);
        let window = [100., 100., 900., 700.];
        assert!(overlaps([850., 650., 950., 750.], window));
        assert!(!overlaps([100., 700., 200., 730.], window));
        assert!(!overlaps([300., 300., 300., 300.], window));
        let node = |kind, name: &str| Node {
            e: Cf::string("test").unwrap(),
            kind,
            names: vec![name.into()],
        };
        let text = [node(Kind::Text, "Lancer un Jam")];
        assert!(named(&text, Kind::Button, START).is_none());
        let button = [node(Kind::Button, "Lancer un Jam")];
        assert!(named(&button, Kind::Button, START).is_some());
        assert!(!active(&button));
        assert!(active(&[node(Kind::Button, "Quitter le Jam")]));
    }
}
