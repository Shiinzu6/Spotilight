//! Panneau de paroles locales. Fichiers personnels et recherche LRCLIB.
use crate::langue::{a_traduire, tr};
use crate::{
    app::{Action, App},
    engine, icons as g,
    layout::TOP,
    panels::Pane,
    player::{spotify_uri, Item},
    ui::{wide, Canvas, ACCENT, DIM, HOVER, TEXT},
};
use serde_json::Value;

use crate::platform::sys::Graphics::Gdi::*;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const HEADER: i32 = 64;
const INTRO: i32 = 88;
// Anticiper le suivi visuel sans décaler les repères utilisés au clic.
const DISPLAY_LEAD_MS: u64 = 600;
const STEP: i32 = 26;
const MAX: u64 = 512 * 1024;
#[derive(Default)]
struct Line {
    at: Option<u64>,
    text: String,
    rows: Vec<String>,
    y: i32,
}
#[derive(Default)]
struct Sheet {
    lines: Vec<Line>,
    instrumental: bool,
    source: &'static str,
}
impl Sheet {
    fn synced(&self) -> bool {
        self.lines.first().is_some_and(|l| l.at.is_some())
    }
    fn current(&self, ms: u64) -> Option<usize> {
        if !self.synced() {
            return None;
        }
        self.lines
            .partition_point(|l| l.at <= Some(ms))
            .checked_sub(1)
    }
}
fn timestamp(s: &str) -> Option<u64> {
    let (minutes, rest) = s.split_once(':')?;
    let min = minutes.parse::<u64>().ok().filter(|n| *n < 10000)?;
    let (sec, frac) = rest.split_once('.').unwrap_or((rest, ""));
    let sec = sec.parse::<u64>().ok().filter(|n| *n < 60)?;
    if frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(
        (min * 60 + sec) * 1000
            + frac.parse::<u64>().unwrap_or(0) * 10u64.pow(3 - frac.len() as u32),
    )
}
fn lrc(text: &str) -> Option<Sheet> {
    if text.len() > MAX as usize {
        return None;
    }
    let mut lines = Vec::new();
    let mut offset = 0i64;
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = raw.trim();
        if let Some(s) = rest
            .strip_prefix("[offset:")
            .and_then(|s| s.strip_suffix(']'))
        {
            offset = s.trim().parse::<i64>().unwrap_or(0).clamp(-60000, 60000);
            continue;
        }
        let mut times = Vec::new();
        while let Some((stamp, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
            let Some(ms) = timestamp(stamp) else { break };
            times.push(ms);
            rest = tail.trim_start();
        }
        if rest.len() > 4096 || times.len() > 32 || lines.len() + times.len() > 4000 {
            return None;
        }
        for ms in times {
            lines.push(Line {
                at: Some(ms),
                text: if rest.is_empty() {
                    "♪".into()
                } else {
                    rest.into()
                },
                ..Default::default()
            });
        }
    }
    if !lines.iter().any(|l| l.text != "♪") {
        return None;
    }
    for l in &mut lines {
        l.at = l.at.map(|n| n.saturating_add_signed(-offset));
    }
    lines.sort_by_key(|l| l.at);
    Some(Sheet {
        lines,
        source: a_traduire("Fichier LRC"),
        ..Default::default()
    })
}
fn track_id(uri: &str) -> Option<&str> {
    spotify_uri(uri)?;
    let id = uri.strip_prefix("spotify:track:")?;
    (id.len() == 22).then_some(id)
}
fn read(path: &Path) -> Option<String> {
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(MAX + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= MAX as usize).then_some(text)
}
fn local(id: &str) -> PathBuf {
    engine::home().join("paroles").join(format!("{id}.lrc"))
}
#[path = "lrclib.rs"]
mod lrclib;
use lrclib::{Failure, Reply};
#[derive(Default)]
pub struct Panel {
    uri: String,
    sheet: Sheet,
    pending: Option<Receiver<Reply>>,
    requested: Option<Item>,
    failures: u8,
    error: Option<Failure>,
    pub preview: crate::layout::Motion,
    active: Option<usize>,
    manual: bool,
    center: bool,
    target: Option<i32>,
    size: (i32, i32, u8, bool),
    height: i32,
    retry: Option<Instant>,
    /// La carte du titre précédent reste en place pendant la recherche suivante.
    keep: bool,
}
struct Stage {
    left: i32,
    cover: i32,
    x: i32,
    width: i32,
    font: i32,
    step: i32,
}
impl Stage {
    fn new(w: i32, h: i32) -> Self {
        let span = (w - (w / 10).clamp(56, 112)).min(1320);
        let left = (w - span) / 2;
        let cover = (span * 40 / 100).min((h - 120).max(100));
        let x = left + cover + (w / 26).clamp(28, 66);
        let width = left + span - x;
        let font = (width / 20).clamp(22, 34);
        Self {
            left,
            cover,
            x,
            width,
            font,
            step: font * 5 / 4 + 2,
        }
    }
}
impl Panel {
    #[cfg(test)]
    pub fn demo_sheet(&mut self, text: &str) {
        self.sheet = lrc(text).unwrap();
        self.size = Default::default();
    }
    pub fn has_lines(&self) -> bool {
        !self.sheet.lines.is_empty()
    }
    /// Le panneau de lecture montre la carte des paroles.
    pub fn card(&self) -> bool {
        self.has_lines() || self.keep
    }
    pub fn height(&self) -> i32 {
        self.height
    }
    pub fn manual(&mut self) {
        self.manual = true;
        self.center = false;
        self.target = None;
    }
    pub fn follow(&mut self) {
        self.manual = false;
        self.center = true;
    }
    pub fn take_target(&mut self) -> Option<i32> {
        self.target.take()
    }
    pub fn following(&self) -> bool {
        !self.manual && self.sheet.synced()
    }
    fn status(&self) -> &'static str {
        if self.sheet.instrumental {
            tr("Titre instrumental")
        } else if self.pending.is_some() {
            tr("Recherche des paroles…")
        } else {
            match self.error {
                Some(Failure::Missing) => tr("Paroles introuvables"),
                Some(Failure::Busy) => tr("LRCLIB occupé · nouvel essai prévu"),
                Some(Failure::Offline) => tr("Connexion à LRCLIB impossible"),
                _ => tr("Paroles indisponibles"),
            }
        }
    }
    fn load(&mut self, item: &Item) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.retry = None;
        self.requested = Some(item.clone());
        let item = item.clone();
        std::thread::spawn(move || {
            let result = lrclib::lookup(&item);
            let _ = tx.send(result);
        });
    }
    pub fn layout(&mut self, width: i32, h: i32, font: u8, large: bool) {
        let anchor = if large {
            h / 2
        } else {
            HEADER + (h - HEADER) / 2
        };
        let step = if large {
            Stage::new(width, h).step
        } else {
            STEP
        };
        let reflow = self.size != (width, h, font, large);
        if reflow {
            self.size = (width, h, font, large);
            crate::fonts::set_mode(font);
            let mut y = if large { 32 } else { HEADER + INTRO };
            if large {
                let s = Stage::new(width, h);
                wrap(
                    &mut self.sheet.lines,
                    s.width,
                    &mut y,
                    s.font,
                    s.step,
                    s.font * 3 / 4,
                );
            } else {
                wrap(&mut self.sheet.lines, width - 54, &mut y, 19, STEP, 18);
            }
            self.height = if self.sheet.lines.is_empty() {
                HEADER + INTRO + 170
            } else {
                y + if self.sheet.synced() { h - anchor } else { 20 }
            };
            self.center = !self.manual;
        }
        let midpoint = |l: &Line| l.y + l.rows.len() as i32 * step / 2;
        if !large {
            let to = self
                .active
                .and_then(|i| self.sheet.lines.get(i))
                .map_or(0, midpoint);
            self.preview.limit(self.height);
            if reflow || to == 0 || self.preview.target == 0 || (to - self.preview.pos).abs() > h {
                self.preview.jump(to);
            } else {
                self.preview.target = to;
            }
        }
        if self.center {
            self.center = false;
            self.target = Some(
                self.active
                    .and_then(|i| self.sheet.lines.get(i))
                    .map_or(0, |l| (midpoint(l) - anchor).max(0)),
            );
        }
    }
}
// Reflow only when the panel changes width, never on a playback tick.
fn wrap(lines: &mut [Line], width: i32, y: &mut i32, size: i32, step: i32, gap: i32) {
    let (face, bold) = crate::fonts::face(size, 700);
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return;
        }
        let font = CreateFontW(
            -size * 3,
            0,
            0,
            0,
            bold,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            wide(face).as_ptr(),
        );
        let old = SelectObject(dc, font);
        for line in lines {
            line.y = *y;
            line.rows.clear();
            let mut s = line.text.as_str();
            while !s.is_empty() {
                let utf = wide(s);
                let mut fit = 0;
                let mut extent = Default::default();
                GetTextExtentExPointW(
                    dc,
                    utf.as_ptr(),
                    utf.len() as i32 - 1,
                    (width - 8) * 3,
                    &mut fit,
                    std::ptr::null_mut(),
                    &mut extent,
                );
                let mut n = 0;
                let mut units = 0;
                for ch in s.chars() {
                    units += ch.len_utf16();
                    if units > fit as usize && n != 0 {
                        break;
                    }
                    n += ch.len_utf8();
                }
                if n < s.len() {
                    if let Some(space) = s[..n].rfind(char::is_whitespace).filter(|i| *i > 0) {
                        n = space;
                    }
                }
                line.rows.push(s[..n].to_string());
                s = s[n..].trim_start();
            }
            *y += step * line.rows.len() as i32 + gap;
        }
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteDC(dc);
    }
}
impl App {
    pub fn large_lyrics(&self) -> bool {
        self.lyrics_large && self.panel && self.pane == Pane::Lyrics
    }
    pub fn lyrics_tick(&mut self) -> bool {
        if !self.panel || !matches!(self.pane, Pane::Lyrics | Pane::Now) {
            return false;
        }
        let p = &mut self.lyrics;
        let item = &self.player.item;
        let mut dirty = false;
        if p.uri != item.uri {
            *p = Panel {
                uri: item.uri.clone(),
                keep: p.card(),
                ..Default::default()
            };
            if self.pane == Pane::Lyrics {
                self.now_scroll.jump(0);
            }
            dirty = true;
        }
        let changed = p.requested.as_ref().is_none_or(|q| {
            q.name != item.name
                || q.artist != item.artist
                || q.album != item.album
                || q.duration != item.duration
        });
        if !self.demo
            && track_id(&item.uri).is_some()
            && p.sheet.lines.is_empty()
            && !p.sheet.instrumental
            && p.pending.is_none()
            && (changed || p.retry.is_some_and(|t| Instant::now() >= t))
        {
            if changed {
                p.failures = 0;
                p.error = None;
            }
            p.load(item);
            dirty = true;
        }
        if let Some(rx) = &p.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    p.pending = None;
                    match result.unwrap_or(Err(Failure::Offline)) {
                        Ok(sheet) => {
                            p.sheet = sheet;
                            p.size = Default::default();
                            p.error = None;
                            p.failures = 0;
                        }
                        Err(error) => {
                            p.error = Some(error);
                            let delay = match error {
                                Failure::Missing => 120,
                                Failure::Busy => 60,
                                Failure::Offline => [2, 6, 20, 60][usize::from(p.failures.min(3))],
                            };
                            p.failures = p.failures.saturating_add(1);
                            p.retry = Some(Instant::now() + Duration::from_secs(delay));
                        }
                    }
                    dirty = true;
                }
            }
        }
        // Sans réponse utile, la carte disparaît. Une coupure d'un instant ne compte pas.
        let waiting =
            p.pending.is_some() || p.failures == 1 && matches!(p.error, Some(Failure::Offline));
        if p.keep && !waiting {
            p.keep = false;
            dirty = true;
        }
        let active = p
            .sheet
            .current(self.player.position().saturating_add(DISPLAY_LEAD_MS));
        if p.active != active {
            p.active = active;
            p.center = !p.manual;
            dirty = true;
        }
        dirty
    }
    pub fn paste_lyrics(&mut self, text: Option<&str>) {
        let Some(id) = track_id(&self.player.item.uri).filter(|_| !self.demo) else {
            return;
        };
        let Some((text, sheet)) = text.and_then(|s| Some((s, lrc(s)?))) else {
            self.tell(tr("Copie le texte LRC avec des repères [mm:ss.xx]."));
            return;
        };
        let path = local(id);
        if path.exists() {
            self.tell(tr("Un fichier LRC existe déjà pour ce titre."));
            return;
        }
        if fs::create_dir_all(engine::home().join("paroles"))
            .and_then(|_| fs::write(path, text))
            .is_err()
        {
            self.tell(tr("Impossible de sauvegarder les paroles."));
            return;
        }
        self.lyrics = Panel {
            uri: self.player.item.uri.clone(),
            sheet,
            ..Default::default()
        };
        self.lyrics_tick();
    }
}
impl Canvas {
    pub fn lyrics_preview(&mut self, a: &App, x: i32, y: i32, w: i32, h: i32) {
        let p = &a.lyrics;
        let synced = p.sheet.synced();
        let label = if synced {
            tr("Paroles synchronisées")
        } else {
            tr("Aperçu des paroles")
        };
        self.text(x + 16, y + 10, w - 62, 30, label, 15, 700, TEXT, 0);
        self.zone(x, y, w, h, Action::Lyrics);
        // Le dernier contrôle dessiné a priorité sur la carte.
        if self.hover == Some(Action::FullPreview) {
            self.fill(x + w - 42, y + 9, 32, 32, 16, HOVER);
        }
        self.icon(x + w - 26, y + 25, g::FULL, 16, Action::FullPreview, false);
        if p.sheet.lines.is_empty() || p.uri != a.player.item.uri {
            let status = if p.uri != a.player.item.uri {
                tr("Recherche des paroles…")
            } else {
                p.status()
            };
            self.text(x + 16, y + 58, w - 32, 32, status, 18, 700, TEXT, 0);
            return;
        }
        let top = y + 44;
        let bottom = y + h - 8;
        let shift = if synced {
            ((top + bottom) / 2 - p.preview.pos).min(top - p.sheet.lines[0].y)
        } else {
            top - p.sheet.lines[0].y
        };
        self.clipped(x + 10, top, w - 20, bottom - top, |c| {
            let first = p
                .sheet
                .lines
                .partition_point(|l| l.y + shift < top)
                .saturating_sub(1);
            for (index, line) in p.sheet.lines.iter().enumerate().skip(first) {
                let row = shift + line.y;
                if row >= bottom {
                    break;
                }
                let color = if p.active == Some(index) || !synced {
                    TEXT
                } else {
                    0xb3b3b3
                };
                for (j, text) in line.rows.iter().enumerate() {
                    c.text(
                        x + 14,
                        row + j as i32 * STEP,
                        w - 28,
                        STEP,
                        text,
                        19,
                        700,
                        color,
                        0,
                    );
                }
            }
        });
    }
    pub fn large_lyrics(&mut self, a: &App) {
        let w = self.w;
        let h = self.h - TOP - crate::layout::FOOT;
        let glass = crate::glass::enabled();
        self.fill(
            0,
            0,
            w,
            self.h,
            0,
            if glass { 0x010101 } else { crate::ui::BG },
        );
        self.fill(7, TOP, w - 15, h, 12, crate::ui::CARD);
        if glass {
            crate::render::rim(self.dc, self.rect(7, TOP, w - 15, h), self.px(12));
        }
        self.text(
            crate::ui::LEAD + 28,
            0,
            w - 320,
            TOP,
            tr("Paroles"),
            19,
            700,
            TEXT,
            0,
        );
        self.icon(
            w - crate::ui::TRAIL - 46,
            31,
            g::RESTORE,
            20,
            Action::ExpandLyrics,
            false,
        );
        let p = &a.lyrics;
        if p.manual && p.sheet.synced() {
            self.icon(
                w - crate::ui::TRAIL - 98,
                31,
                g::MICROPHONE,
                20,
                Action::FollowLyrics,
                true,
            );
        }
        let s = Stage::new(w, h);
        let item = &a.player.item;
        let y = TOP + (h - s.cover - 74) / 2;
        self.cover(a, s.left, y, s.cover, &item.cover, 0);
        self.text(
            s.left,
            y + s.cover + 14,
            s.cover,
            34,
            &item.name,
            24,
            700,
            TEXT,
            0,
        );
        self.text(
            s.left,
            y + s.cover + 48,
            s.cover,
            24,
            &item.artist,
            16,
            500,
            DIM,
            0,
        );
        self.draw_large_lines(a, s, h);
    }
    pub fn large_lyrics_rect(&self) -> crate::platform::sys::Foundation::RECT {
        let h = self.h - TOP - crate::layout::FOOT;
        let s = Stage::new(self.w, h);
        self.rect(s.x - 14, TOP, s.width + 28, h)
    }
    pub fn scroll_large_lyrics(&mut self, a: &App) {
        let h = self.h - TOP - crate::layout::FOOT;
        let s = Stage::new(self.w, h);
        self.hits
            .retain(|hit| !matches!(hit.action, Action::LyricAt(_)));
        if !self.restore_glass(a, self.large_lyrics_rect(), crate::Redraw::Now) {
            self.clipped(s.x - 14, TOP, s.width + 28, h, |c| {
                if crate::glass::enabled() {
                    c.fill(s.x - 14, TOP, s.width + 28, h, 0, 0x010101);
                }
                c.fill(7, TOP, c.w - 15, h, 12, crate::ui::CARD);
                if crate::glass::enabled() {
                    crate::render::rim(c.dc, c.rect(7, TOP, c.w - 15, h), c.px(12));
                }
            });
        }
        self.draw_large_lines(a, s, h);
    }
    fn draw_large_lines(&mut self, a: &App, s: Stage, h: i32) {
        let p = &a.lyrics;
        let top = TOP - a.now_scroll.pos;
        self.clipped(s.x - 14, TOP, s.width + 28, h, |c| {
            if p.sheet.lines.is_empty() {
                c.lyrics_body(
                    a,
                    s.x - 18,
                    top + (h - 320).max(0) / 2 - HEADER,
                    s.width + 36,
                );
                return;
            }
            let first = p
                .sheet
                .lines
                .partition_point(|l| l.y + top < TOP)
                .saturating_sub(1);
            for (i, line) in p.sheet.lines.iter().enumerate().skip(first) {
                let y = top + line.y;
                if y >= TOP + h {
                    break;
                }
                let n = s.step * line.rows.len() as i32;
                let active = p.active == Some(i);
                let act = line.at.map(Action::LyricAt);
                let hot = act.is_some() && c.hover == act;
                if hot {
                    c.fill(s.x - 12, y - 6, s.width + 24, n + 12, 10, HOVER);
                }
                let first_row = ((TOP - y).max(0) / s.step) as usize;
                let synced = p.sheet.synced();
                let size = if active || !synced {
                    s.font
                } else {
                    s.font - 2
                };
                for (j, text) in line.rows.iter().enumerate().skip(first_row) {
                    let row = y + j as i32 * s.step;
                    if row >= TOP + h {
                        break;
                    }
                    let mid = row + s.step / 2 - TOP;
                    let edge = mid.min(h - mid).clamp(0, 90);
                    let (color, opacity) = if active {
                        (ACCENT, 255)
                    } else if hot || !synced {
                        (TEXT, 255)
                    } else {
                        (0xb4b4b4, (142 + edge * 113 / 90) as u8)
                    };
                    crate::lettering::paint_faded(
                        c.dc,
                        c.rect(s.x, row, s.width, s.step),
                        text,
                        c.px(size),
                        (size, 700),
                        crate::glass::ink(color),
                        opacity,
                    );
                }
                if let Some(action) = act {
                    c.zone(s.x - 12, y - 6, s.width + 24, n + 12, action);
                }
            }
        });
    }
    pub fn lyrics_header(&mut self, a: &App, x: i32, w: i32) {
        self.text(
            x + 18,
            TOP,
            w - 106,
            HEADER,
            tr("Paroles"),
            18,
            700,
            TEXT,
            0,
        );
        self.icon(
            x + w - 72,
            TOP + 32,
            g::FULL,
            18,
            Action::ExpandLyrics,
            false,
        );
        if a.lyrics.manual && a.lyrics.sheet.synced() {
            self.icon(
                x + w - 112,
                TOP + 32,
                g::MICROPHONE,
                18,
                Action::FollowLyrics,
                true,
            );
        }
    }
    pub fn lyrics_body(&mut self, a: &App, x: i32, top: i32, w: i32) {
        let p = &a.lyrics;
        let y = top + HEADER;
        let title = if a.player.item.name.is_empty() {
            tr("Aucun titre en cours")
        } else {
            &a.player.item.name
        };
        self.text(x + 18, y, w - 36, 28, title, 17, 700, TEXT, 0);
        let mode = if p.sheet.synced() {
            tr("Synchronisées")
        } else {
            tr("Texte")
        };
        let sub = if p.sheet.lines.is_empty() {
            a.player.item.artist.clone()
        } else {
            format!("{mode} · {}", tr(p.sheet.source))
        };
        self.label(x + 18, y + 28, w - 36, 22, &sub);
        self.fill(x + 18, y + 64, w - 36, 1, 0, crate::ui::LINE);
        if p.sheet.lines.is_empty() {
            let status = p.status();
            self.text(x + 18, y + INTRO, w - 36, 30, status, 17, 700, TEXT, 0);
            if !a.demo && track_id(&a.player.item.uri).is_some() && p.pending.is_none() {
                self.button(
                    x + 18,
                    y + INTRO + 50,
                    w - 36,
                    tr("Coller un texte LRC"),
                    Action::PasteLyrics,
                    false,
                );
                self.button(
                    x + 18,
                    y + INTRO + 102,
                    w - 36,
                    tr("Ouvrir le titre dans Spotify"),
                    Action::OpenItem,
                    false,
                );
            }
            return;
        }
        let first = p
            .sheet
            .lines
            .partition_point(|l| l.y + top < TOP + HEADER)
            .saturating_sub(1);
        for (i, line) in p.sheet.lines.iter().enumerate().skip(first) {
            let y = top + line.y;
            if y >= self.h - crate::layout::FOOT {
                break;
            }
            let n = line.rows.len() as i32 * STEP;
            let act = line.at.map(Action::LyricAt);
            let hot = act.is_some() && self.hover == act;
            let active = p.active == Some(i);
            if active || hot {
                self.fill(x + 10, y - 6, w - 20, n + 12, 9, HOVER);
            }
            let first_row = ((TOP + HEADER - y).max(0) / STEP) as usize;
            for (j, text) in line.rows.iter().enumerate().skip(first_row) {
                let row = y + j as i32 * STEP;
                if row >= self.h - crate::layout::FOOT {
                    break;
                }
                self.text(
                    x + 24,
                    row,
                    w - 54,
                    STEP,
                    text,
                    19,
                    700,
                    if active || hot || !p.sheet.synced() {
                        TEXT
                    } else {
                        DIM
                    },
                    0,
                );
            }
            if let Some(action) = act {
                self.zone(x + 10, y - 6, w - 20, n + 12, action);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timing_pause_and_backward_seek() {
        let sheet = lrc("[ar:test]\n[offset:+200]\n[00:02.30][00:06.1]A\n[00:04.573]B").unwrap();
        assert_eq!(sheet.current(2099), None);
        assert_eq!(sheet.current(2100), Some(0));
        assert_eq!(sheet.current(4373), Some(1));
        assert_eq!(sheet.current(5900), Some(2));
        assert_eq!(sheet.current(2101), Some(0));
        assert!(lrc("texte sans horodatage").is_none());
        assert!(lrc("[00:70]A").is_none());
        assert!(track_id("spotify:track:../nope").is_none());
    }
    #[test]
    fn visual_lead_preserves_seek_targets_in_all_views() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.show_pane(Pane::Now);
        a.lyrics_tick();
        a.lyrics.sheet = lrc("[00:00.00]A\n[00:02.00]B").unwrap();
        for action in [Action::BackToNow, Action::Lyrics, Action::ExpandLyrics] {
            a.act(action, 0, None);
            for (at, index) in [(1399, 0), (1400, 1), (1399, 0)] {
                a.player.begin_seek(at);
                a.lyrics_tick();
                assert_eq!(a.lyrics.active, Some(index));
                assert_eq!(a.player.position(), at);
                assert_eq!(a.lyrics.sheet.lines[1].at, Some(2000));
            }
        }
    }
    #[test]
    fn card_leaves_the_now_panel_without_lyrics() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.show_pane(Pane::Now);
        a.lyrics_tick();
        let height = |a: &App| crate::panels::content_height(a, 320, 600);
        let without = height(&a);
        assert!(!a.lyrics.card());
        a.lyrics.sheet = lrc("[00:01]A").unwrap();
        a.lyrics_tick();
        assert!(a.lyrics.card());
        let with = height(&a);
        assert!(with > without);
        // Titre suivant : la carte attend la réponse, puis part une seule fois.
        let next = |a: &mut App, uri: &str| {
            let (tx, rx) = mpsc::channel();
            a.lyrics = Panel {
                uri: uri.into(),
                keep: a.lyrics.card(),
                pending: Some(rx),
                ..Default::default()
            };
            a.player.item.uri = uri.into();
            a.lyrics_tick();
            tx
        };
        let tx = next(&mut a, "second");
        assert_eq!(height(&a), with);
        tx.send(Err(Failure::Missing)).unwrap();
        assert!(a.lyrics_tick());
        assert_eq!(height(&a), without);
        // Sans carte au départ, la recherche ne la fait pas apparaître.
        let tx = next(&mut a, "third");
        assert_eq!(height(&a), without);
        tx.send(Ok(lrc("[00:01]B").unwrap())).unwrap();
        a.lyrics_tick();
        assert_eq!(height(&a), with);
        // Une coupure réseau d'un instant garde la carte, une panne la retire.
        let tx = next(&mut a, "fourth");
        tx.send(Err(Failure::Offline)).unwrap();
        a.lyrics_tick();
        assert_eq!(height(&a), with);
        a.lyrics.failures = 2;
        a.lyrics_tick();
        assert_eq!(height(&a), without);
        // Un titre instrumental n'a rien à montrer non plus.
        a.lyrics.keep = true;
        a.lyrics.sheet.instrumental = true;
        a.lyrics.error = None;
        a.lyrics_tick();
        assert_eq!(height(&a), without);
    }
    #[test]
    fn delayed_reply_does_not_replace_another_track() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.show_pane(Pane::Lyrics);
        a.lyrics_tick();
        let (tx, rx) = mpsc::channel();
        a.lyrics.pending = Some(rx);
        a.player.item.uri = "other".into();
        a.lyrics_tick();
        assert!(tx.send(Ok(lrc("[00:01]X").unwrap())).is_err());
        assert!(a.lyrics.sheet.lines.is_empty());
    }
    #[test]
    fn centered_wrapped_lyrics() {
        for (w, h, big) in [(320, 716, false), (1400, 716, true)] {
            let mut panel=Panel{sheet:lrc("[00:01]A\n[00:02]Un long exemple qui doit pouvoir occuper plusieurs rangées selon la largeur disponible pour cette vue.\n[00:03]B").unwrap(),..Default::default()};
            panel.sheet.lines.extend((0..12).map(|_| Line {
                text: "Exemple".into(),
                ..Default::default()
            }));
            for i in 0..panel.sheet.lines.len() {
                panel.active = Some(i);
                panel.follow();
                panel.layout(w, h, 0, big);
                let target = panel.take_target().unwrap();
                let line = &panel.sheet.lines[i];
                let step = if big { Stage::new(w, h).step } else { STEP };
                if i == 0 {
                    assert_eq!(line.y, if big { 32 } else { HEADER + INTRO });
                    assert_eq!(target, 0);
                }
                assert!((0..=(panel.height - h).max(0)).contains(&target));
                assert_eq!(
                    line.y + line.rows.len() as i32 * step / 2 - target,
                    (line.y + line.rows.len() as i32 * step / 2).min(if big {
                        h / 2
                    } else {
                        (h + HEADER) / 2
                    })
                );
            }
        }
    }
    #[test]
    fn preview_to_panel_or_stage() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.show_pane(Pane::Now);
        a.lyrics_tick();
        a.lyrics.sheet =
            lrc("[00:00.01]Première ligne\n[00:30.00]Deuxième ligne\n[01:30.00]Troisième ligne")
                .unwrap();
        a.lyrics_tick();
        assert_eq!(a.lyrics.active, Some(1));
        a.fit(1400, 890);
        assert!(!a.lyrics.sheet.lines[1].rows.is_empty());
        let frame = crate::render::Surface::new(1400, 890, |v| v.fill(0)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w: 1400,
            h: 890,
            scale: 1.,
            hover: None,
            hits: vec![],
        };
        c.draw(&a);
        let b = c
            .hits
            .iter()
            .find(|h| h.action == Action::FullPreview)
            .unwrap()
            .rect;
        let hit = |x, y| c.hits.iter().rev().find(|h| h.hit(x, y)).unwrap().action;
        assert_eq!(hit(b.left + 16, b.top + 16), Action::FullPreview);
        assert_eq!(hit(b.left - 100, b.top + 64), Action::Lyrics);
        a.act(Action::FullPreview, 0, None);
        assert!(a.large_lyrics());
        a.act(Action::ExpandLyrics, 0, None);
        assert!(a.panel && a.pane == Pane::Now);
        a.act(Action::Lyrics, 0, None);
        assert!(a.pane == Pane::Lyrics && !a.large_lyrics());
        a.act(Action::ExpandLyrics, 0, None);
        assert!(a.large_lyrics());
        a.act(Action::ExpandLyrics, 0, None);
        assert!(a.pane == Pane::Lyrics && !a.large_lyrics());
        a.act(Action::BackToNow, 0, None);
        assert!(a.panel && a.pane == Pane::Now);
        assert_eq!(a.lyrics.active, Some(1));
        a.player.item.uri = "other".into();
        a.lyrics_tick();
        assert!(a.lyrics.sheet.lines.is_empty());
    }
    #[test]
    fn lyric_panel_actions_and_wrapping() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.act(Action::Lyrics, 0, None);
        assert!(a.panel && a.pane == Pane::Lyrics);
        a.lyrics.sheet=lrc("[00:00.10]Un exemple de ligne suffisamment longue pour occuper plusieurs rangées.\n[00:01.00]Test").unwrap();
        a.lyrics_tick();
        a.fit(1400, 890);
        assert!(a.lyrics.sheet.lines[0].rows.len() > 1);
        let frame = crate::render::Surface::new(1400, 890, |v| v.fill(0)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w: 1400,
            h: 890,
            scale: 1.,
            hover: None,
            hits: vec![],
        };
        c.draw(&a);
        assert!(c.hits.iter().any(|h| h.action == Action::Lyrics));
        assert!(c.hits.iter().any(|h| h.action == Action::LyricAt(100)));
        assert!(c.hits.iter().any(|h| h.action == Action::ExpandLyrics));
        a.act(Action::ExpandLyrics, 0, None);
        assert!(a.large_lyrics());
        for (w, h) in [(850, 570), (1400, 890), (1920, 1020)] {
            a.fit(w, h);
            let frame = crate::render::Surface::new(w, h, |v| v.fill(0)).unwrap();
            let mut large = Canvas {
                dc: frame.dc,
                w,
                h,
                scale: 1.,
                hover: None,
                hits: vec![],
            };
            large.draw(&a);
            for action in [Action::ExpandLyrics, Action::Lyrics, Action::LyricAt(100)] {
                assert!(large.hits.iter().any(|hit| hit.action == action), "{w}");
            }
        }
        a.act(Action::ExpandLyrics, 0, None);
        assert!(!a.large_lyrics());
        assert_eq!(a.lyrics.sheet.lines.len(), 2);
        a.lyrics.manual();
        a.act(Action::FollowLyrics, 0, None);
        assert!(!a.lyrics.manual);
        a.player.item.uri = "spotify:track:1234567890123456789012".into();
        a.lyrics_tick();
        assert!(a.lyrics.sheet.lines.is_empty());
    }
}
