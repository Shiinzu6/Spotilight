//! Popup d'un titre déjà liké : le ranger dans des playlists ou le retirer des likes.
//! Rien n'est envoyé avant « Terminé ».
use crate::langue::{contenu, titres, tr};
use crate::platform::sys::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use crate::{
    app::{Action, App},
    catalog::{Done, Edit, Edited, View},
    icons as g,
    layout::{FOOT, TOP},
    player::Item,
    render,
    ui::{Canvas, ACCENT, DIM, LINE, TEXT},
    Window,
};
use std::{
    collections::{HashMap, HashSet},
    ptr::null_mut,
    sync::mpsc::{Receiver, TryRecvError},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Fond de la popup : ne fait rien, mais ne la ferme pas.
    Panel,
    Close,
    Search,
    New,
    Name,
    Liked,
    List(usize),
    Save,
}

struct Row {
    uri: String,
    name: String,
    count: String,
    cover: String,
}

pub struct Picker {
    item: Item,
    x: i32,
    y: i32,
    rows: Vec<Row>,
    likes: usize,
    query: String,
    /// Nom de la playlist à créer, une fois « Nouvelle playlist » choisi.
    name: Option<String>,
    naming: bool,
    keep_like: bool,
    /// Playlists qui contiennent déjà le titre, d'après les copies locales.
    known: HashSet<String>,
    /// Celles affichées dans « Enregistré dans ». Figé dès le premier geste,
    /// pour qu'aucune ligne ne bouge sous le pointeur.
    shelf: HashSet<String>,
    touched: bool,
    wanted: HashMap<String, bool>,
    lookup: Option<Receiver<Vec<String>>>,
    scroll: i32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    Head(&'static str),
    Liked,
    List(usize),
    Empty(&'static str),
}
impl Line {
    fn height(self) -> i32 {
        match self {
            Line::Head(_) => 34,
            _ => ROW,
        }
    }
}

const W: i32 = 336;
const ROW: i32 = 54;
const HEAD: i32 = 136;
const TAIL: i32 = 58;
const TALLEST: i32 = 520;
const PAD: i32 = 8;
const SURFACE: u32 = 0x242424;
const RECENT: usize = 12;

fn recent_path() -> std::path::PathBuf {
    crate::engine::home().join("playlists-recentes.json")
}
/// Dernières playlists utilisées dans Spotilight : l'API ne donne pas de date.
fn recent() -> Vec<String> {
    if cfg!(test) {
        return vec![];
    }
    std::fs::read(recent_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn remember(uris: &[String]) {
    if cfg!(test) || uris.is_empty() {
        return;
    }
    let mut all = uris.to_vec();
    all.extend(recent().into_iter().filter(|u| !uris.contains(u)));
    all.truncate(RECENT);
    if let Ok(bytes) = serde_json::to_vec(&all) {
        let _ = std::fs::write(recent_path(), bytes);
    }
}
/// Un titre de plus ou de moins, dans la forme du cache.
fn recount(text: &str, delta: i64) -> Option<String> {
    let n: i64 = text.split_once(' ')?.0.parse().ok()?;
    Some(crate::catalog::song_count((n + delta).max(0) as u64))
}

impl Picker {
    fn checked(&self, uri: &str) -> bool {
        self.wanted
            .get(uri)
            .copied()
            .unwrap_or_else(|| self.known.contains(uri))
    }
    fn edits(&self) -> Vec<Edit> {
        let mut edits: Vec<_> = self
            .rows
            .iter()
            .filter(|r| self.checked(&r.uri) != self.known.contains(&r.uri))
            .map(|r| {
                if self.checked(&r.uri) {
                    Edit::Add(r.uri.clone())
                } else {
                    Edit::Remove(r.uri.clone())
                }
            })
            .collect();
        if let Some(name) = self.name.as_deref().map(str::trim) {
            if !name.is_empty() {
                edits.push(Edit::Create(name.to_owned()));
            }
        }
        edits
    }
    fn changed(&self) -> bool {
        !self.keep_like || !self.edits().is_empty()
    }
    fn lines(&self) -> Vec<Line> {
        self.filtered(&self.query.trim().to_lowercase())
    }
    fn filtered(&self, query: &str) -> Vec<Line> {
        let matches = |s: &str| query.is_empty() || s.to_lowercase().contains(query);
        let (shelf, others): (Vec<_>, Vec<_>) = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches(&r.name))
            .partition(|(_, r)| self.shelf.contains(&r.uri));
        let liked = matches(tr("Titres likés"));
        let mut lines = vec![];
        if liked || !shelf.is_empty() {
            lines.push(Line::Head(tr("Enregistré dans")));
        }
        if liked {
            lines.push(Line::Liked);
        }
        lines.extend(shelf.iter().map(|(i, _)| Line::List(*i)));
        if !others.is_empty() {
            lines.push(Line::Head(tr("Tes playlists")));
            lines.extend(others.iter().map(|(i, _)| Line::List(*i)));
        } else if self.rows.is_empty() {
            lines.push(Line::Empty(tr("Aucune playlist disponible.")));
        } else if lines.is_empty() {
            lines.push(Line::Empty(tr("Aucune playlist trouvée.")));
        }
        lines
    }
    /// Position et taille. La hauteur ne dépend pas de la recherche en cours.
    fn bounds(&self, width: i32, height: i32) -> [i32; 4] {
        let content: i32 = self.filtered("").iter().map(|l| l.height()).sum();
        let bottom = height - FOOT - PAD;
        let w = W.min(width - 2 * PAD);
        let h = (HEAD + content + TAIL).min(TALLEST).min(bottom - TOP - PAD);
        let below = self.y + 16;
        let top = if below + h <= bottom {
            below
        } else {
            self.y - 16 - h
        };
        [
            (self.x - 24).clamp(PAD, (width - PAD - w).max(PAD)),
            top.clamp(TOP + PAD, (bottom - h).max(TOP + PAD)),
            w,
            h,
        ]
    }
    fn max_scroll(&self, width: i32, height: i32) -> i32 {
        let [_, _, _, h] = self.bounds(width, height);
        let content: i32 = self.lines().iter().map(|l| l.height()).sum();
        (content - (h - HEAD - TAIL)).max(0)
    }
    pub fn wheel(&mut self, dy: i32, width: i32, height: i32) {
        self.touched = true;
        self.scroll = (self.scroll + dy).clamp(0, self.max_scroll(width, height));
    }
    fn field(&mut self) -> &mut String {
        match &mut self.name {
            Some(name) if self.naming => name,
            _ => &mut self.query,
        }
    }
    /// Accueille la réponse du thread de la bibliothèque. Vrai s'il faut redessiner.
    fn receive(&mut self) -> bool {
        match self.lookup.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(lists)) => {
                self.known = lists.into_iter().collect();
                if !self.touched {
                    self.shelf = self.known.clone();
                }
                self.lookup = None;
                true
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.lookup = None;
                false
            }
            _ => false,
        }
    }
}

impl App {
    /// Le titre visé par un bouton de like, s'il est déjà liké.
    pub(crate) fn liked_track(&self, action: Action) -> Option<Item> {
        if !matches!(
            action,
            Action::LikeCurrent | Action::Like(_) | Action::SuggestLike(_)
        ) {
            return None;
        }
        self.menu_track(action)
            .filter(|t| t.uri.starts_with("spotify:track:") && self.liked(&t.uri))
    }
    pub(crate) fn open_picker(&mut self, item: Item, x: i32, y: i32) {
        let mut lists: Vec<_> = (0..self.web.lists.items.len())
            .map(|slot| &self.web.lists.items[self.order.index(slot)])
            .filter(|p| self.web.playlist_target(p))
            .collect();
        let recent = recent();
        lists.sort_by_key(|p| recent.iter().position(|u| *u == p.uri).unwrap_or(RECENT));
        let mut seen = HashSet::new();
        let rows: Vec<_> = lists
            .into_iter()
            .filter(|p| seen.insert(p.uri.as_str()))
            .map(|p| Row {
                uri: p.uri.clone(),
                name: p.name.clone(),
                count: p.album.clone(),
                cover: p.cover.clone(),
            })
            .collect();
        let lookup = (!self.demo && !rows.is_empty()).then(|| {
            let uris = rows.iter().map(|r| r.uri.clone()).collect();
            self.web.holding(item.uri.clone(), uris)
        });
        self.profile_menu = false;
        self.online.focus = false;
        self.searching = false;
        self.select_all = false;
        self.hot_handle = None;
        self.picker = Some(Picker {
            item,
            x,
            y,
            rows,
            likes: self.web.likes.total,
            query: String::new(),
            name: None,
            naming: false,
            keep_like: true,
            known: Default::default(),
            shelf: Default::default(),
            touched: false,
            wanted: Default::default(),
            lookup,
            scroll: 0,
        });
        self.reset_caret();
    }
    pub(crate) fn pick(&mut self, pick: Pick) {
        let Some(p) = &mut self.picker else {
            return;
        };
        p.touched = true;
        self.select_all = false;
        match pick {
            Pick::Panel => return,
            Pick::Close => self.picker = None,
            Pick::Search => p.naming = false,
            Pick::New | Pick::Name => {
                p.name.get_or_insert_with(String::new);
                p.naming = true;
            }
            Pick::Liked => p.keep_like = !p.keep_like,
            Pick::List(i) => {
                if let Some(uri) = p.rows.get(i).map(|r| r.uri.clone()) {
                    let on = !p.checked(&uri);
                    p.wanted.insert(uri, on);
                }
            }
            Pick::Save => self.save_picks(),
        }
        self.reset_caret();
    }
    pub(crate) fn picker_escape(&mut self) {
        match &mut self.picker {
            Some(p) if p.naming => {
                p.name = None;
                p.naming = false;
                self.select_all = false;
            }
            _ => self.picker = None,
        }
    }
    pub(crate) fn picker_return(&mut self) {
        if self.picker.as_ref().is_some_and(Picker::changed) {
            self.pick(Pick::Save);
        }
    }
    pub(crate) fn picker_input(&mut self, text: &str) {
        let Some(p) = &mut self.picker else {
            return;
        };
        p.touched = true;
        let clear = std::mem::take(&mut self.select_all);
        let field = p.field();
        if clear {
            field.clear();
        }
        for c in text.chars() {
            if c == '\u{8}' {
                if !clear {
                    field.pop();
                }
            } else if !c.is_control() && field.chars().count() < 100 {
                field.push(c);
            }
        }
        if !p.naming {
            p.scroll = 0;
        }
        self.reset_caret();
    }
    pub(crate) fn picker_select_all(&mut self) {
        self.select_all = self.picker.as_mut().is_some_and(|p| !p.field().is_empty());
    }
    fn save_picks(&mut self) {
        let Some(p) = &self.picker else {
            return;
        };
        if self.demo {
            self.picker = None;
            self.tell(tr(
                "Les playlists et les likes restent inchangés dans l’aperçu.",
            ));
            return;
        }
        let (item, edits, keep_like) = (p.item.clone(), p.edits(), p.keep_like);
        let busy = !edits.is_empty();
        if busy {
            // La sélection reste ouverte si la demande ne part pas.
            if let Err(reason) = self.web.edit_lists(item.clone(), edits) {
                self.tell(&reason);
                return;
            }
        }
        self.picker = None;
        if !keep_like && self.liked(&item.uri) {
            self.like(item.uri);
        }
        if busy {
            self.tell(tr("Enregistrement dans tes playlists…"));
        }
    }
    pub(crate) fn picker_tick(&mut self) -> bool {
        let mut dirty = self.picker.as_mut().is_some_and(Picker::receive);
        if let Some(result) = self.web.poll_edits() {
            match result {
                Ok(done) => self.finish_edits(done),
                Err(reason) => self.tell(&reason),
            }
            dirty = true;
        }
        dirty
    }
    /// L'affichage ne change qu'ici, avec ce que Spotify a confirmé.
    fn finish_edits(&mut self, (track, outcomes): Edited) {
        let mut messages = vec![];
        let mut failures = vec![];
        let mut used = vec![];
        for outcome in outcomes {
            let (uri, delta) = match &outcome.edit {
                Edit::Add(uri) => (uri.clone(), 1),
                Edit::Remove(uri) => (uri.clone(), -1),
                Edit::Create(_) => (String::new(), 0),
            };
            let index = self.web.lists.items.iter().position(|v| v.uri == uri);
            let name = match (&outcome.edit, index) {
                (Edit::Create(name), _) => name.clone(),
                (_, Some(i)) => self.web.lists.items[i].name.clone(),
                _ => tr("Playlist").to_owned(),
            };
            match outcome.done {
                Done::Failed(reason) => {
                    failures.push(trf!("{nom} : {raison}", nom = name, raison = reason));
                    continue;
                }
                Done::Present => {
                    messages.push(trf!("Déjà dans {nom}.", nom = name));
                    continue;
                }
                Done::Added => messages.push(trf!("Ajouté à {nom}.", nom = name)),
                Done::Unchecked => messages.push(trf!(
                    "Ajouté à {nom}, trop longue pour y chercher un doublon.",
                    nom = name
                )),
                Done::Removed => messages.push(trf!("Retiré de {nom}.", nom = name)),
                Done::Created(mut list, failed) => {
                    if let Some(reason) = failed {
                        failures.push(trf!(
                            "Playlist {nom} créée, mais vide : {raison}",
                            nom = name,
                            raison = reason
                        ));
                    } else {
                        messages.push(trf!("Playlist {nom} créée avec ce titre.", nom = name));
                    }
                    if list.name.is_empty() {
                        list.name = name;
                    }
                    if list.cover.is_empty() {
                        list.cover.clone_from(&track.cover);
                    }
                    used.push(list.uri.clone());
                    if !self.web.lists.items.iter().any(|p| p.uri == list.uri) {
                        // À la fin : les vues ouvertes gardent leur position.
                        self.web.lists.items.push(*list);
                        self.web.lists.total += 1;
                    }
                    continue;
                }
            }
            if delta > 0 {
                used.push(uri);
            }
            let Some(i) = index else { continue };
            if let Some(count) = recount(&self.web.lists.items[i].album, delta) {
                self.web.lists.items[i].album = count;
            }
            if self.web.selected == Some(i) {
                if self.view == View::Playlist(i) && self.web.pending.is_none() {
                    self.web.load(self.view, true);
                } else if self.view != View::Playlist(i) {
                    self.web.selected = None;
                }
            }
        }
        remember(&used);
        // Un échec passe toujours avant le reste.
        let done = messages.len();
        failures.append(&mut messages);
        if failures.len() > 1 && failures.len() == done {
            self.tell(&trf!("{n} playlists traitées.", n = done));
        } else {
            self.tell(&failures.join("  "));
        }
    }
}

impl Window {
    /// Souris et clavier pendant que la popup est ouverte : rien n'atteint la page.
    pub(crate) unsafe fn picker_message(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
        let over = |hits: &[crate::ui::Hit]| {
            let (px, py) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            match hits.iter().rev().find(|h| h.hit(px, py)).map(|h| h.action) {
                Some(Action::Pick(pick)) => pick,
                _ => Pick::Close,
            }
        };
        match msg {
            WM_MOUSEMOVE => {
                let pick = over(&self.hits);
                SetCursor(LoadCursorW(
                    null_mut(),
                    match pick {
                        Pick::Search | Pick::Name => IDC_IBEAM,
                        Pick::Panel => IDC_ARROW,
                        _ => IDC_HAND,
                    },
                ));
                if self.hover == Some(Action::Pick(pick)) {
                    return;
                }
                self.hover = Some(Action::Pick(pick));
            }
            WM_LBUTTONUP => {
                let pick = over(&self.hits);
                self.app.pick(pick);
                if self.app.picker.is_none() {
                    self.hover = None;
                }
            }
            WM_RBUTTONUP => {
                if over(&self.hits) == Pick::Close {
                    self.app.picker = None;
                }
                self.hover = None;
            }
            WM_MOUSEWHEEL => {
                let (w, h, _) = self.dimensions(hwnd);
                if let Some(p) = &mut self.app.picker {
                    p.wheel(-((wp >> 16) as i16 as i32), w, h);
                }
                self.hover = None;
            }
            WM_CHAR => {
                if let Some(c) = crate::editing::character(wp as u16) {
                    self.app.picker_input(c.encode_utf8(&mut [0; 4]));
                }
            }
            WM_KEYDOWN => {
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_MENU as i32) >= 0;
                match wp as u16 {
                    VK_ESCAPE => self.app.picker_escape(),
                    VK_RETURN => self.app.picker_return(),
                    VK_A if ctrl => self.app.picker_select_all(),
                    VK_V if ctrl => {
                        let text = crate::clipboard(hwnd).unwrap_or_default();
                        self.app
                            .picker_input(text.lines().next().unwrap_or_default().trim());
                    }
                    VK_DELETE if self.app.select_all => self.app.picker_input("\u{8}"),
                    _ => return,
                }
            }
            _ => return,
        }
        crate::tips::reset();
        self.repaint(hwnd);
    }
}

impl Canvas {
    pub(crate) fn playlist_picker(&mut self, a: &App) {
        let Some(p) = &a.picker else {
            return;
        };
        let [x, y, w, h] = p.bounds(self.w, self.h);
        self.zone(0, 0, self.w, self.h, Action::Pick(Pick::Close));
        let frosted = cfg!(target_os = "macos") && crate::glass::enabled();
        if frosted {
            #[cfg(target_os = "macos")]
            render::popup(
                self.dc,
                self.rect(x, y, w, h),
                self.px(12),
                self.px(18),
                crate::glass::popup(),
            );
        } else {
            self.fill(x, y, w, h, 12, 0x454545);
            self.fill(x + 1, y + 1, w - 2, h - 2, 11, SURFACE);
        }
        self.zone(x, y, w, h, Action::Pick(Pick::Panel));
        // Sur le verre du Mac, éclaircir le fond au lieu de le teinter.
        let tile = |c: &Canvas, [x, y, w, h]: [i32; 4], r: i32, light: u32, color: u32| {
            if frosted {
                render::shape(c.dc, c.rect(x, y, w, h), c.px(r), (light << 24) | 0xffffff);
            } else {
                c.fill(x, y, w, h, r, color);
            }
        };

        self.text(
            x + 18,
            y + 10,
            w - 36,
            26,
            tr("Ajouter à la playlist"),
            13,
            700,
            DIM,
            0,
        );
        tile(self, [x + 12, y + 40, w - 24, 38], 6, 0x1c, 0x383838);
        self.glyph(x + 31, y + 59, g::SEARCH, 17, DIM);
        self.search_text(
            a,
            self.rect(x + 50, y + 40, w - 72, 38),
            &p.query,
            tr("Rechercher une playlist"),
            14,
            !p.naming,
        );
        self.zone(x + 12, y + 40, w - 24, 38, Action::Pick(Pick::Search));

        let action = Action::Pick(if p.name.is_some() {
            Pick::Name
        } else {
            Pick::New
        });
        if p.name.is_some() {
            tile(self, [x + 12, y + 86, w - 24, 38], 6, 0x1c, 0x383838);
        } else if self.hover == Some(action) {
            tile(self, [x + 12, y + 86, w - 24, 38], 6, 0x14, 0x393939);
        }
        self.glyph(x + 31, y + 105, g::ADD, 17, TEXT);
        if let Some(name) = &p.name {
            self.search_text(
                a,
                self.rect(x + 50, y + 86, w - 72, 38),
                name,
                tr("Nom de la nouvelle playlist"),
                14,
                p.naming,
            );
        } else {
            self.text(
                x + 50,
                y + 86,
                w - 72,
                38,
                tr("Nouvelle playlist"),
                14,
                500,
                TEXT,
                0,
            );
        }
        self.zone(x + 12, y + 86, w - 24, 38, action);
        tile(self, [x + 14, y + HEAD - 5, w - 28, 1], 0, 0x24, LINE);

        let top = y + HEAD;
        let view = h - HEAD - TAIL;
        let lines = p.lines();
        let content: i32 = lines.iter().map(|l| l.height()).sum();
        let scroll = p.scroll.clamp(0, (content - view).max(0));
        self.clipped(x + 1, top, w - 2, view, |c| {
            let mut at = top - scroll;
            for line in lines {
                let height = line.height();
                if at + height > top && at < top + view {
                    c.picker_line(a, p, line, [x, at, w], &tile);
                }
                at += height;
            }
        });
        if content > view {
            let bar = (view * view / content).max(28);
            let at = top + (view - bar) * scroll / (content - view);
            tile(self, [x + w - 6, at, 3, bar], 1, 0x50, 0x707070);
        }

        let foot = y + h - TAIL;
        tile(self, [x + 14, foot, w - 28, 1], 0, 0x24, LINE);
        let changed = p.changed();
        let cancel = Action::Pick(Pick::Close);
        let right = x + w - 14 - if changed { 112 } else { 0 };
        self.text(
            right - 88,
            foot + 10,
            88,
            38,
            tr("Annuler"),
            14,
            700,
            if self.hover == Some(cancel) {
                TEXT
            } else {
                DIM
            },
            crate::platform::sys::Graphics::Gdi::DT_CENTER,
        );
        self.zone(right - 88, foot + 10, 88, 38, cancel);
        if changed {
            let save = Action::Pick(Pick::Save);
            self.button(x + w - 118, foot + 10, 104, tr("Terminé"), save, true);
        }
    }

    fn picker_line(
        &mut self,
        a: &App,
        p: &Picker,
        line: Line,
        [x, y, w]: [i32; 3],
        tile: &dyn Fn(&Canvas, [i32; 4], i32, u32, u32),
    ) {
        let (pick, name, count, on) = match line {
            Line::Head(text) => {
                self.text(x + 18, y + 4, w - 36, 28, text, 13, 700, DIM, 0);
                return;
            }
            Line::Empty(text) => {
                self.label(x + 18, y, w - 36, ROW, text);
                return;
            }
            Line::Liked => (
                Pick::Liked,
                tr("Titres likés"),
                if p.likes > 0 {
                    titres(p.likes).into()
                } else {
                    "".into()
                },
                p.keep_like,
            ),
            Line::List(i) => {
                let row = &p.rows[i];
                let on = p.checked(&row.uri);
                (Pick::List(i), row.name.as_str(), contenu(&row.count), on)
            }
        };
        let action = Action::Pick(pick);
        let hot = self.hover == Some(action);
        if hot {
            tile(self, [x + 8, y, w - 16, ROW], 6, 0x14, 0x393939);
        }
        match line {
            Line::List(i) => self.cover(a, x + 18, y + 7, 40, &p.rows[i].cover, i),
            _ => self.heart(a, x + 18, y + 7, 40),
        }
        let space = w - 70 - 48;
        if count.is_empty() {
            self.text(x + 70, y, space, ROW, name, 15, 500, TEXT, 0);
        } else {
            self.text(x + 70, y + 6, space, 23, name, 15, 500, TEXT, 0);
            self.text(x + 70, y + 29, space, 18, &count, 12, 400, DIM, 0);
        }
        let (cx, cy) = (x + w - 30, y + ROW / 2);
        if on {
            self.glyph(cx, cy, g::TICK, 21, ACCENT);
        } else {
            // Anneau : le centre reprend le fond de la ligne.
            let ring = [cx - 9, cy - 9, 18, 18];
            if !frosted_ring(self, ring) {
                self.fill(
                    ring[0],
                    ring[1],
                    18,
                    18,
                    9,
                    if hot { TEXT } else { 0x909090 },
                );
                let back = if hot { 0x393939 } else { SURFACE };
                self.fill(cx - 8, cy - 8, 16, 16, 8, back);
            }
        }
        self.zone(x + 8, y, w - 16, ROW, action);
    }
}

/// Sur le verre, le fond est translucide : un liseré appuyé sert de case vide.
fn frosted_ring(c: &Canvas, [x, y, w, h]: [i32; 4]) -> bool {
    let frosted = cfg!(target_os = "macos") && crate::glass::enabled();
    if frosted {
        render::shape(c.dc, c.rect(x, y, w, h), c.px(9), 0x0cffffff);
        // Le liseré du verre est très léger : le superposer pour qu'il se voie.
        for _ in 0..6 {
            render::rim(c.dc, c.rect(x, y, w, h), c.px(9));
        }
    }
    frosted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Outcome;

    const TRACK: &str = "spotify:track:aaaaaaaaaaaaaaaaaaaaaa";
    fn list(i: usize) -> String {
        format!("spotify:playlist:{i:022}")
    }
    /// Bibliothèque de démonstration, avec les identifiants qui lui manquent.
    fn setup() -> App {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.player.item.uri = TRACK.into();
        let mut item = a.player.item.clone();
        item.added = "2026-12-29".into();
        a.web.likes.items.insert(0, item);
        a.web.likes.total = 3521;
        for (i, p) in a.web.lists.items.iter_mut().enumerate() {
            p.uri = list(i);
            p.album = format!("{} titres", 12 + i * 37);
        }
        a
    }
    fn open(a: &mut App) {
        let item = a.liked_track(Action::LikeCurrent).expect("titre liké");
        a.open_picker(item, 262, 822);
    }
    fn known(a: &mut App, i: usize) {
        let p = a.picker.as_mut().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        p.lookup = Some(rx);
        tx.send(vec![list(i)]).unwrap();
        assert!(p.receive());
    }

    #[test]
    fn only_an_already_liked_track_opens_the_popup() {
        let mut a = setup();
        assert!(a.liked_track(Action::LikeCurrent).is_some());
        assert!(a.liked_track(Action::CurrentAlbum).is_none());
        a.player.item.uri = "spotify:track:bbbbbbbbbbbbbbbbbbbbbb".into();
        assert!(a.liked_track(Action::LikeCurrent).is_none());
    }

    #[test]
    fn only_real_changes_are_sent() {
        let mut a = setup();
        open(&mut a);
        known(&mut a, 2);
        let edits = |a: &App| a.picker.as_ref().unwrap().edits();
        assert!(!a.picker.as_ref().unwrap().changed());
        a.pick(Pick::List(2));
        assert_eq!(edits(&a), [Edit::Remove(list(2))]);
        a.pick(Pick::List(2));
        a.pick(Pick::List(4));
        assert_eq!(edits(&a), [Edit::Add(list(4))]);
        a.pick(Pick::New);
        a.picker_input("  ");
        assert_eq!(edits(&a).len(), 1);
        a.picker_input("Été");
        assert_eq!(edits(&a)[1], Edit::Create("Été".into()));
        a.picker_escape();
        assert_eq!(edits(&a).len(), 1);
        a.pick(Pick::Close);
        assert!(a.picker.is_none() && a.liked(TRACK));
    }

    #[test]
    fn a_late_answer_updates_the_boxes_without_moving_the_rows() {
        let mut a = setup();
        open(&mut a);
        let before = a.picker.as_ref().unwrap().lines();
        a.pick(Pick::List(5));
        known(&mut a, 5);
        let p = a.picker.as_ref().unwrap();
        assert_eq!(p.lines(), before);
        assert!(p.checked(&list(5)) && !p.changed());
    }

    #[test]
    fn unliking_waits_for_done_then_uses_the_usual_path() {
        let mut a = setup();
        a.demo = false;
        a.web.connected = true;
        open(&mut a);
        a.pick(Pick::Liked);
        assert!(a.liked(TRACK));
        a.picker_return();
        assert!(a.picker.is_none() && !a.liked(TRACK));
    }

    #[test]
    fn the_preview_never_writes() {
        let mut a = setup();
        open(&mut a);
        a.pick(Pick::Liked);
        a.pick(Pick::List(1));
        a.pick(Pick::Save);
        assert!(a.picker.is_none() && a.liked(TRACK) && !a.notice.is_empty());
    }

    #[test]
    fn counts_only_move_once_spotify_has_confirmed() {
        let mut a = setup();
        let track = a.player.item.clone();
        let outcome = |i, done| Outcome {
            edit: Edit::Add(list(i)),
            done,
        };
        a.finish_edits((
            track.clone(),
            vec![
                outcome(0, Done::Added),
                outcome(1, Done::Present),
                outcome(2, Done::Failed("429".into())),
            ],
        ));
        let count = |a: &App, i: usize| a.web.lists.items[i].album.clone();
        assert_eq!(count(&a, 0), "13 titres");
        assert_eq!(count(&a, 1), "49 titres");
        assert_eq!(count(&a, 2), "86 titres");
        assert!(a.notice.starts_with(&a.web.lists.items[2].name));
        let n = a.web.lists.items.len();
        let new = Item {
            uri: list(99),
            name: "Été".into(),
            ..Default::default()
        };
        a.finish_edits((
            track,
            vec![Outcome {
                edit: Edit::Create("Été".into()),
                done: Done::Created(Box::new(new), None),
            }],
        ));
        assert_eq!(a.web.lists.items.len(), n + 1);
        assert_eq!(a.web.lists.items[n].uri, list(99));
    }

    #[test]
    fn search_filters_and_a_long_list_scrolls_to_its_end() {
        let mut a = setup();
        open(&mut a);
        let name = a.picker.as_ref().unwrap().rows[3].name.to_uppercase();
        a.picker_input(&name);
        let p = a.picker.as_mut().unwrap();
        assert!(p.lines().contains(&Line::List(3)));
        assert!(!p.lines().contains(&Line::Liked));
        p.query = "zzzz".into();
        assert!(matches!(p.lines()[..], [Line::Empty(_)]));
        p.query.clear();
        p.wheel(100_000, 790, 555);
        assert_eq!(p.scroll, p.max_scroll(790, 555));
        p.wheel(-100_000, 790, 555);
        assert_eq!(p.scroll, 0);
    }

    /// Vrais messages de souris et de clavier, du clic sur la coche à « Annuler ».
    #[test]
    fn mouse_and_keyboard_never_reach_the_page_behind() {
        let mut win = Window {
            pip: Default::default(),
            pending: None,
            animation: None,
            scene: None,
            frame: None,
            slider: None,
            queue_drag: None,
            app: setup(),
            hits: vec![],
            hover: None,
            scale: 1.,
        };
        let image = render::Surface::new(1400, 890, |p| p.fill(0)).unwrap();
        let draw = |win: &mut Window| {
            let mut c = Canvas {
                dc: image.dc,
                w: 1400,
                h: 890,
                scale: 1.,
                hover: None,
                hits: vec![],
            };
            c.draw(&win.app);
            c.playlist_picker(&win.app);
            win.hits = c.hits;
        };
        let at = |win: &Window, action| {
            let r = win.hits.iter().rev().find(|h| h.action == action);
            let r = r.unwrap_or_else(|| panic!("{action:?}")).rect;
            ((((r.top + r.bottom) / 2) << 16) | ((r.left + r.right) / 2)) as LPARAM
        };
        let wheel = (-240i32 << 16) as isize as WPARAM;
        unsafe {
            let h = null_mut();
            draw(&mut win);
            let tick = at(&win, Action::LikeCurrent);
            win.handle(h, WM_LBUTTONDOWN, 0, tick);
            win.handle(h, WM_LBUTTONUP, 0, tick);
            let p = win.app.picker.as_mut().expect("popup ouverte");
            (p.x, p.y) = (262, 822);
            draw(&mut win);
            let row = at(&win, Action::Pick(Pick::List(0)));
            win.handle(h, WM_MOUSEMOVE, 0, row);
            assert_eq!(win.hover, Some(Action::Pick(Pick::List(0))));
            win.handle(h, WM_LBUTTONDOWN, 0, row);
            win.handle(h, WM_LBUTTONUP, 0, row);
            let picker = |win: &Window| win.app.picker.as_ref().unwrap().edits();
            assert_eq!(picker(&win), [Edit::Add(list(0))]);
            let page = win.app.page.target;
            win.handle(h, WM_MOUSEWHEEL, wheel, row);
            assert_eq!(win.app.page.target, page);
            assert!(win.app.picker.as_ref().unwrap().scroll > 0);
            for c in "ab".encode_utf16() {
                win.handle(h, WM_CHAR, c as WPARAM, 0);
            }
            win.handle(h, WM_CHAR, 8, 0);
            assert_eq!(win.app.picker.as_ref().unwrap().query, "a");
            assert!(win.app.query.is_empty());
            draw(&mut win);
            let cancel = at(&win, Action::Pick(Pick::Close));
            assert!(cancel != 0);
            win.handle(h, WM_KEYDOWN, VK_ESCAPE as WPARAM, 0);
            assert!(win.app.picker.is_none() && win.app.liked(TRACK));
        }
    }

    /// SILLAGE_PICKER=<dossier> SILLAGE_LANGUE=en écrit aussi les images.
    #[test]
    fn popup_stays_inside_every_window_and_theme() {
        let dir = std::env::var_os("SILLAGE_PICKER").map(std::path::PathBuf::from);
        let mut a = setup();
        open(&mut a);
        known(&mut a, 1);
        a.pick(Pick::List(4));
        for (theme, glass, pastel) in [
            ("classique", false, None),
            ("glass", true, None),
            ("pastel", false, Some(0xb9a7ef)),
            ("glass-pastel", true, Some(0xb9a7ef)),
        ] {
            for (w, h, scale) in [(790, 555, 1.), (1400, 890, 2.), (992, 680, 1.5)] {
                crate::glass::enable(glass);
                crate::glass::set_pastel(pastel, 60);
                a.options.glass = glass;
                a.options.glass_unavailable = false;
                a.options.pastel = pastel;
                a.fit(w, h);
                let p = a.picker.as_mut().unwrap();
                (p.x, p.y) = (262, h - 70);
                let (pw, ph) = ((w as f32 * scale) as i32, (h as f32 * scale) as i32);
                let image = render::Surface::new(pw, ph, |p| p.fill(0)).unwrap();
                let mut c = Canvas {
                    dc: image.dc,
                    w,
                    h,
                    scale,
                    hover: Some(Action::Pick(Pick::List(5))),
                    hits: vec![],
                };
                c.draw(&a);
                let page = c.hits.len();
                c.playlist_picker(&a);
                let hits = &c.hits[page..];
                for want in [Pick::Search, Pick::New, Pick::Liked, Pick::Save] {
                    assert!(
                        hits.iter().any(|b| b.action == Action::Pick(want)),
                        "{want:?}"
                    );
                }
                for b in &hits[1..] {
                    assert!(b.rect.left >= 0 && b.rect.right <= pw);
                    assert!(b.rect.top >= c.px(TOP) && b.rect.bottom <= c.px(h - FOOT));
                }
                if let Some(dir) = &dir {
                    let pixels =
                        unsafe { std::slice::from_raw_parts(image.bits, (pw * ph) as usize) };
                    let mut out = format!("P6 {pw} {ph} 255\n").into_bytes();
                    for v in pixels {
                        // Le verre est translucide : fond gris uniforme derrière.
                        let back = if glass {
                            (255 - (v >> 24)) * 74 / 255
                        } else {
                            0
                        };
                        out.extend([16, 8, 0].map(|s| ((v >> s & 255) + back).min(255) as u8));
                    }
                    std::fs::write(dir.join(format!("{theme}-{w}.ppm")), out).unwrap();
                }
            }
        }
        crate::glass::set_pastel(None, 60);
        crate::glass::enable(false);
    }
}
