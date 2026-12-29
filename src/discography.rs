//! Pages artiste et album. Toutes les mesures sont en pixels logiques.
use crate::langue::tr;
use crate::platform::sys::{
    Foundation::RECT,
    Graphics::Gdi::{DT_CENTER, DT_RIGHT},
};
use crate::{
    app::{Action, App},
    art::{mix, Art},
    catalog::View,
    icons as g,
    layout::{FOOT, TOP},
    player::{clock, Item},
    render,
    ui::{Canvas, ACCENT, CARD, DIM, HOVER, LINE, TEXT},
};
use std::cell::RefCell;

const GAP: i32 = 24;
const BAR: i32 = 64;
const HEAD: i32 = 36;
const TILE_TEXT: i32 = 86;

struct Layout {
    artist: bool,
    pad: i32,
    hero: i32,
    buttons: i32,
    columns: usize,
    tile: i32,
    first: i32,
    count: usize,
    credits: i32,
    shelf: i32,
    cards: i32,
    bottom: i32,
    indices: Vec<usize>,
    can_expand: bool,
}

fn matches_filter(item: &Item, filter: u8) -> bool {
    match filter {
        1 => kind(item) == "Album",
        2 => matches!(kind(item), "Single" | "EP"),
        _ => true,
    }
}

impl Layout {
    fn new(a: &App, w: i32, h: i32) -> Self {
        let artist = a.view == View::Artist;
        let pad = 16 + ((w - 600).clamp(0, 424) * 8 + 212) / 424;
        let hero = if artist {
            (h * 40 / 100).clamp(190, 448).min(w * 65 / 100)
        } else {
            (h * 30 / 100).clamp(158, 307).min(w / 2)
        };
        let buttons = if h < 735 { 76 } else { 104 };
        let columns = ((w - 2 * pad + GAP) / 178).clamp(2, 10);
        let tile = ((w - 2 * pad + GAP) / columns - GAP).min(220);
        let columns = columns as usize;
        let first = TOP + hero + buttons + if artist { 42 } else { HEAD + 14 };
        let total = a.web.detail.items.len();
        let count = if artist && !a.more_tracks {
            total.min(5)
        } else {
            total
        };
        let after = first
            + (count as i32 * a.row_height()).max(if artist && w - 2 * pad >= 820 {
                100
            } else {
                32
            });
        let credits = after + 26;
        let meta = if year(&a.web.entity).is_empty() {
            0
        } else {
            21
        } + a.web.credits.len() as i32 * 17;
        let shelf = if artist {
            after + if total > 5 { 88 } else { 48 }
        } else {
            credits + meta + 58
        };
        let cards = shelf + if artist { 104 } else { 48 };
        let mut indices: Vec<_> = a
            .web
            .releases
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                if artist {
                    matches_filter(r, a.release_filter)
                } else {
                    r.uri.is_empty() || r.uri != a.web.entity.uri
                }
            })
            .map(|(i, _)| i)
            .collect();
        let can_expand = indices.len() > columns;
        if !artist || !a.all_releases {
            indices.truncate(columns);
        }
        let rows = indices.len().div_ceil(columns) as i32;
        let bottom = if rows > 0 {
            cards + rows * (tile + TILE_TEXT) + 12
        } else if artist && !a.web.releases.is_empty() {
            cards + 56
        } else if artist {
            shelf
        } else {
            credits + meta + 30
        };
        Self {
            artist,
            pad,
            hero,
            buttons,
            columns,
            tile,
            first,
            count,
            credits,
            shelf,
            cards,
            bottom,
            indices,
            can_expand,
        }
    }
}

pub fn rows_top(a: &App, w: i32, h: i32) -> i32 {
    Layout::new(a, w, h).first
}
pub fn shelf_top(a: &App, w: i32, h: i32) -> i32 {
    Layout::new(a, w, h).shelf
}
pub fn content_bottom(a: &App, w: i32, h: i32) -> i32 {
    Layout::new(a, w, h).bottom
}
pub fn release_indices(a: &App, w: i32, h: i32) -> Vec<usize> {
    let m = Layout::new(a, w, h);
    let stride = m.tile + TILE_TEXT;
    let top = m.cards - a.page.pos;
    m.indices
        .into_iter()
        .enumerate()
        .filter_map(|(k, i)| {
            let y = top + (k / m.columns) as i32 * stride;
            (y + stride >= TOP - 120 && y < h - FOOT + stride).then_some(i)
        })
        .collect()
}

fn release_date(item: &Item) -> String {
    let months =
        tr("janvier février mars avril mai juin juillet août septembre octobre novembre décembre");
    let year = year(item);
    let part = |i| {
        item.added
            .split('-')
            .nth(i)
            .and_then(|s| s.parse::<usize>().ok())
    };
    let Some(month) = part(1)
        .filter(|m| (1..=12).contains(m))
        .and_then(|m| months.split(' ').nth(m - 1))
    else {
        return year.to_owned();
    };
    if let Some(day) = part(2).filter(|d| (1..=31).contains(d)) {
        crate::dates::date(day, month, year)
    } else {
        format!("{month} {year}")
    }
}

fn year(item: &Item) -> &str {
    item.added
        .get(..4)
        .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or("")
}

fn kind(item: &Item) -> &str {
    if item.album.is_empty() {
        "Album"
    } else {
        &item.album
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_filters_keep_original_album_indices() {
        let mut a = App::new(false);
        a.view = View::Artist;
        a.web.detail.items = vec![Item::default(); 9];
        for i in 0..10 {
            a.web.releases.push(Item {
                album: if i % 2 == 0 { "Album" } else { "Single" }.into(),
                ..Default::default()
            });
        }
        let first = Layout::new(&a, 1158, 1020);
        assert_eq!(first.count, 5);
        assert_eq!(first.indices.len(), 6);
        a.more_tracks = true;
        a.all_releases = true;
        a.release_filter = 2;
        let expanded = Layout::new(&a, 1158, 1020);
        assert_eq!(expanded.shelf - first.shelf, 4 * a.row_height());
        assert_eq!(expanded.indices, [1, 3, 5, 7, 9]);
        a.page.pos = expanded.shelf - TOP - BAR;
        assert_eq!(release_indices(&a, 1158, 1020), expanded.indices);
        a.release_filter = 1;
        assert_eq!(Layout::new(&a, 416, 570).indices, [0, 2, 4, 6, 8]);
    }

    #[test]
    fn album_credits_push_releases_down() {
        let mut a = App::new(false);
        a.view = View::Album;
        a.web.entity.added = "2025-11-04".into();
        a.web.releases.push(Item::default());
        assert_eq!(release_date(&a.web.entity), "4 novembre 2025");
        let before = content_bottom(&a, 416, 570);
        a.web.credits = vec!["© Test".into(), "℗ Test".into()];
        assert_eq!(content_bottom(&a, 416, 570), before + 34);
    }
}

// Moyenne pondérée par la saturation, en échantillonnant la pochette.
fn color(art: &Art) -> u32 {
    let mut sum = [0u32; 3];
    let mut weight = 0;
    for &p in art.pixels.iter().step_by((art.pixels.len() / 196).max(1)) {
        let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
        let k = 20 + r.max(g).max(b) - r.min(g).min(b);
        for (total, channel) in sum.iter_mut().zip([r, g, b]) {
            *total += k * channel;
        }
        weight += k;
    }
    let [r, g, b] = sum.map(|v| v / weight.max(1));
    let peak = r.max(g).max(b).max(1);
    let ch = |v: u32| 21 + v * peak.clamp(80, 144) / peak;
    ch(r) << 16 | ch(g) << 8 | ch(b)
}

// Une seule photo de profil précalculée, recadrée, sans image carrée pleine
// résolution conservée en mémoire. Le défilement ne change pas la clé.
struct Banner {
    id: u64,
    w: i32,
    h: i32,
    surface: render::Surface,
}
thread_local! {static BANNER: RefCell<Option<Banner>>=const{RefCell::new(None)};}
impl Banner {
    fn draw(c: &Canvas, rect: RECT, art: &Art) {
        let w = (rect.right - rect.left).min(1440);
        let h = ((rect.bottom - rect.top) * w / (rect.right - rect.left).max(1)).max(1);
        BANNER.with_borrow_mut(|cache| {
            if cache.as_ref().is_none_or(|b| {
                b.id != art.generation
                    || (!render::RESIZING.get() && (b.w != w || (b.h - h).abs() > 1))
            }) {
                let Some(surface) = render::Surface::new(w, h, |pixels| pixels.fill(0xff181818))
                else {
                    return;
                };
                let top = -(w - h) * 37 / 100;
                render::picture(
                    surface.dc,
                    RECT {
                        left: 0,
                        top,
                        right: w,
                        bottom: top + w,
                    },
                    0,
                    art,
                );
                render::overlay(
                    surface.dc,
                    RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    },
                    0x10000000,
                    0xa8000000,
                );
                *cache = Some(Banner {
                    id: art.generation,
                    w,
                    h,
                    surface,
                });
            }
            if let Some(b) = cache {
                b.surface.place(c.dc, rect);
            }
        });
    }
}

impl Canvas {
    pub(crate) fn discography(&mut self, a: &App, left: i32, end: i32) {
        let w = end - left;
        let m = Layout::new(a, w, self.h);
        let x = left + m.pad;
        let width = w - 2 * m.pad;
        let scroll = a.page.pos;
        let y = TOP - scroll;
        let first = m.first - scroll;
        let tracks = &a.web.detail.items;
        let data = &a.web.entity;
        let bottom = self.h - FOOT;
        let sticky = y + m.hero + m.buttons / 2 <= TOP + BAR / 2;
        let tracks_end = first + m.count as i32 * a.row_height();
        let pinned =
            !m.artist && sticky && first - HEAD - 14 <= TOP + BAR && tracks_end > TOP + BAR + HEAD;
        let clip = TOP + if sticky { BAR } else { 0 } + if pinned { HEAD } else { 0 };
        let image = (a.demo || !data.cover.is_empty() && a.library.loaded(&data.cover))
            .then(|| a.library.get(&data.cover, 0));
        let glass = crate::glass::enabled();
        let tone = if glass {
            CARD
        } else {
            image.map_or(0x465363, color)
        };
        let dark = if glass {
            CARD
        } else if m.artist {
            0x343434
        } else {
            mix(tone, CARD, 0.54)
        };
        let current = !data.uri.is_empty()
            && a.player.playing()
            && (a.player.context.uri == data.uri
                || (!m.artist && a.player.item.album_uri == data.uri));
        let play = if current {
            Action::Play
        } else {
            Action::StartList
        };
        self.fill(left, TOP, w, bottom - TOP, 0, CARD);
        self.clipped(left, clip, w, bottom - clip, |c| {
            if !glass && y + m.hero + 184 > clip {
                c.gradient(
                    left,
                    y + m.hero,
                    w,
                    184,
                    if m.artist {
                        0x282828
                    } else {
                        mix(tone, CARD, 0.72)
                    },
                    CARD,
                );
            }
            if y + m.hero > clip {
                if !glass {
                    c.gradient(left, y, w, m.hero, tone, dark);
                }
                let base = y + m.hero - m.pad;
                if m.artist {
                    if let Some(art) = image {
                        Banner::draw(c, c.rect(left, y, w, m.hero), art);
                    }
                    let size = (width * 17 / (10 * data.name.chars().count().max(1) as i32))
                        .clamp(28, (m.hero / 3).clamp(28, 96));
                    c.text(
                        x - 2,
                        base - size - 54,
                        width + 2,
                        size + 18,
                        &data.name,
                        size,
                        900,
                        TEXT,
                        0,
                    );
                    c.text(x, base - 26, width, 24, tr("Artiste"), 16, 600, TEXT, 0);
                } else {
                    let n = (m.hero - 2 * m.pad).min(232).min(width / 3);
                    c.cover(a, x, base - n, n, &data.cover, 0);
                    let tx = x + n + m.pad;
                    let tw = end - m.pad - tx;
                    let size = (tw * 17 / (10 * data.name.chars().count().max(1) as i32))
                        .clamp(22, (n * 42 / 100).clamp(26, 96));
                    c.text(tx, base - size - 74, tw, 22, kind(data), 14, 600, TEXT, 0);
                    c.text(
                        tx - 2,
                        base - size - 49,
                        tw + 2,
                        size + 16,
                        &data.name,
                        size,
                        900,
                        TEXT,
                        0,
                    );
                    let link = !data.artist.is_empty() && (a.demo || !data.artist_uri.is_empty());
                    let hot = link && c.hover == Some(Action::EntityArtist);
                    let len = crate::lettering::paint(
                        c.dc,
                        c.rect(tx, base - 25, tw, 25),
                        &data.artist,
                        c.px(14),
                        (14, 700),
                        if hot && !glass { ACCENT } else { TEXT },
                        0,
                    );
                    let len = if len > 0 {
                        (len as f32 / c.scale).ceil() as i32
                    } else {
                        data.artist.chars().count() as i32 * 8
                    };
                    if link {
                        if glass && hot {
                            c.fill(tx, base - 4, len.min(tw), 1, 0, TEXT);
                        }
                        c.zone(tx, base - 26, tw.min(len + 3), 26, Action::EntityArtist);
                    }
                    let mut meta = String::new();
                    if !year(data).is_empty() {
                        meta.push_str(&format!(" • {}", year(data)));
                    }
                    if !tracks.is_empty() {
                        let secs = tracks.iter().map(|t| t.duration / 1000).sum::<u64>();
                        meta.push_str(" • ");
                        meta.push_str(&crate::langue::titres(tracks.len()));
                        if secs >= 3600 {
                            meta.push_str(&trf!(
                                ", {h} h {min} min",
                                h = secs / 3600,
                                min = secs % 3600 / 60
                            ));
                        } else if secs > 0 {
                            meta.push_str(&trf!(
                                ", {min} min {s} s",
                                min = secs / 60,
                                s = secs % 60
                            ));
                        }
                    }
                    if tw - len >= 58 {
                        c.text(
                            tx + len,
                            base - 25,
                            tw - len,
                            25,
                            &meta,
                            14,
                            500,
                            0xd1d1d1,
                            0,
                        );
                    }
                }
            }
            if !tracks.is_empty() && y + m.hero + m.buttons > clip {
                let mid = y + m.hero + m.buttons / 2;
                let d = if m.buttons < 90 { 46 } else { 56 };
                c.play(x + d / 2, mid, d, play, !current, !glass);
                c.icon(
                    x + d + 39,
                    mid,
                    g::SHUFFLE,
                    30,
                    Action::Shuffle,
                    a.shuffling(),
                );
                if !m.artist {
                    c.text(
                        x + width - 115,
                        mid - 16,
                        84,
                        32,
                        if a.dense { tr("Compact") } else { tr("Liste") },
                        14,
                        500,
                        if c.hover == Some(Action::Density) {
                            TEXT
                        } else {
                            DIM
                        },
                        DT_RIGHT,
                    );
                    c.glyph(x + width - 14, mid, g::LIST, 16, DIM);
                    c.zone(x + width - 110, mid - 16, 110, 32, Action::Density);
                }
            }
            if tracks.is_empty() {
                let status = (y + m.hero + 18).max(clip + 12);
                if !a.online.detail_error.is_empty() {
                    c.text(
                        x,
                        status,
                        width - 132,
                        38,
                        &a.online.detail_error,
                        14,
                        500,
                        if glass { TEXT } else { 0xffcfad },
                        0,
                    );
                    c.button(
                        x + width - 120,
                        status,
                        120,
                        tr("Réessayer"),
                        Action::RetryDetail,
                        false,
                    );
                    return;
                }
                c.label(
                    x,
                    status,
                    width,
                    36,
                    if a.online.detail_loading {
                        tr("Chargement depuis Spotify…")
                    } else {
                        tr("Aucun titre disponible.")
                    },
                );
            }
            let split = m.artist && width >= 820;
            let track_width = if split { (width - GAP) / 2 } else { width };
            if m.artist && !tracks.is_empty() {
                c.text(
                    x,
                    first - 42,
                    track_width,
                    32,
                    tr("Titres"),
                    24,
                    800,
                    TEXT,
                    0,
                );
                if split && first + 96 > clip && first - 42 < bottom {
                    c.detail_likes(
                        a,
                        x + track_width + GAP,
                        first,
                        width - track_width - GAP,
                        image,
                    );
                }
            } else if !m.artist && !pinned && !tracks.is_empty() {
                c.detail_columns(x, first - HEAD - 14, width, false);
            }
            let rh = a.row_height();
            let start = ((clip - first).max(0) / rh) as usize;
            for (i, t) in tracks.iter().enumerate().take(m.count).skip(start) {
                let yy = first + i as i32 * rh;
                if yy >= bottom {
                    break;
                }
                c.detail_track(a, x, yy, track_width, i, t);
            }
            if m.artist && tracks.len() > 5 {
                let hot = c.hover == Some(Action::MoreTracks);
                c.text(
                    x + 16,
                    tracks_end + 8,
                    160,
                    40,
                    if a.more_tracks {
                        tr("Afficher moins")
                    } else {
                        tr("Afficher plus")
                    },
                    14,
                    700,
                    if hot { TEXT } else { DIM },
                    0,
                );
                c.zone(x + 8, tracks_end + 8, 136, 40, Action::MoreTracks);
            }
            if !m.artist {
                let mut info = m.credits - scroll;
                let date = release_date(data);
                if !date.is_empty() {
                    c.label(x, info, width, 21, &date);
                    info += 21;
                }
                for line in &a.web.credits {
                    c.text(x, info, width, 17, line, 12, 400, DIM, 0);
                    info += 17;
                }
            }
            if !a.web.releases.is_empty() && m.shelf - scroll < bottom {
                c.release_shelf(a, x, m.shelf - scroll, width, &m);
            }
        });
        if sticky {
            if !glass {
                self.gradient(left, TOP, w, BAR, dark, dark);
            }
            let shift = if tracks.is_empty() {
                0
            } else {
                self.play(x + 22, TOP + 32, 46, play, !current, !glass);
                58
            };
            self.text(
                x + shift,
                TOP,
                width - shift,
                BAR,
                &data.name,
                24,
                800,
                TEXT,
                0,
            );
        }
        if pinned {
            self.fill(
                left,
                TOP + BAR,
                w,
                HEAD,
                0,
                if glass { 0x202020 } else { 0x1b1b1b },
            );
            self.detail_columns(x, TOP + BAR, width, false);
        }
        self.now_corners(left, w, bottom - TOP);
    }

    fn detail_likes(&mut self, a: &App, x: i32, y: i32, w: i32, image: Option<&Art>) {
        self.text(x, y - 42, w, 32, tr("Vous avez liké"), 24, 800, TEXT, 0);
        if self.hover == Some(Action::ArtistLikes) {
            self.fill(x - 8, y - 6, w + 8, 100, 8, HOVER);
        }
        if let Some(art) = image {
            render::picture(self.dc, self.rect(x, y, 88, 88), self.px(44), art);
        } else {
            self.fill(x, y, 88, 88, 44, 0x282828);
            self.glyph(x + 44, y + 44, g::PERSON, 34, DIM);
        }
        self.fill(
            x + 63,
            y + 63,
            28,
            28,
            14,
            if crate::glass::enabled() {
                0x171717
            } else {
                CARD
            },
        );
        self.glyph(x + 77, y + 77, g::HEART, 16, ACCENT);
        let name = &a.web.entity.name;
        let count = a
            .web
            .likes
            .items
            .iter()
            .filter(|t| {
                (!t.artist_uri.is_empty() && t.artist_uri == a.web.entity.uri)
                    || t.artist.eq_ignore_ascii_case(name)
            })
            .count();
        let label = if count == 0 {
            tr("Voir mes titres likés").to_owned()
        } else {
            let titres = crate::langue::titres(count);
            if a.web.likes.more {
                trf!("Au moins {titres}", titres = titres)
            } else {
                titres
            }
        };
        self.text(x + 104, y + 19, w - 112, 25, &label, 16, 700, TEXT, 0);
        self.label(x + 104, y + 45, w - 112, 21, &trf!("Par {nom}", nom = name));
        self.zone(x - 8, y - 6, w + 8, 100, Action::ArtistLikes);
    }

    fn release_shelf(&mut self, a: &App, x: i32, y: i32, w: i32, m: &Layout) {
        let compact = w < 620;
        if m.artist {
            self.text(x, y, w - 144, 32, tr("Discographie"), 24, 800, TEXT, 0);
            if m.can_expand {
                self.text(
                    x + w - 144,
                    y,
                    140,
                    32,
                    if a.all_releases {
                        tr("Afficher moins")
                    } else {
                        tr("Tout afficher")
                    },
                    14,
                    700,
                    if self.hover == Some(Action::AllReleases) {
                        TEXT
                    } else {
                        DIM
                    },
                    DT_RIGHT,
                );
                self.zone(x + w - 138, y, 138, 32, Action::AllReleases);
            }
            let mut start = x;
            for (id, label, n) in [
                (0, tr("Toutes les sorties"), 142),
                (1, tr("Albums"), 82),
                (2, tr("Singles et EP"), 117),
            ] {
                let act = Action::FilterReleases(id);
                let on = a.release_filter == id;
                self.fill(
                    start,
                    y + 44,
                    n,
                    32,
                    16,
                    if on {
                        TEXT
                    } else if self.hover == Some(act) {
                        0x404040
                    } else {
                        0x292929
                    },
                );
                self.text(
                    start,
                    y + 44,
                    n,
                    32,
                    label,
                    14,
                    500,
                    if on && crate::glass::enabled() {
                        0x101010
                    } else if on {
                        CARD
                    } else {
                        TEXT
                    },
                    DT_CENTER,
                );
                if !on {
                    self.zone(start, y + 44, n, 32, act);
                }
                start += n + 8;
            }
        } else {
            let title = if compact {
                trf!("De {nom}", nom = a.web.entity.artist)
            } else {
                trf!("Plus de contenus de {nom}", nom = a.web.entity.artist)
            };
            self.text(
                x,
                y,
                w - 174,
                32,
                &title,
                if compact { 20 } else { 24 },
                800,
                TEXT,
                0,
            );
            if a.demo || !a.web.entity.artist_uri.is_empty() {
                self.text(
                    x + w - 170,
                    y,
                    166,
                    32,
                    tr("Voir la discographie"),
                    14,
                    700,
                    if self.hover == Some(Action::ViewDiscography) {
                        TEXT
                    } else {
                        DIM
                    },
                    DT_RIGHT,
                );
                self.zone(x + w - 170, y, 170, 32, Action::ViewDiscography);
            }
        }
        let top = m.cards - a.page.pos;
        if m.indices.is_empty() {
            self.label(x, top, w, 32, tr("Aucune sortie dans cette catégorie."));
        }
        for (k, &i) in m.indices.iter().enumerate() {
            let cy = top + (k / m.columns) as i32 * (m.tile + TILE_TEXT);
            if cy + m.tile + TILE_TEXT < TOP {
                continue;
            }
            if cy - 8 >= self.h - FOOT {
                break;
            }
            let record = &a.web.releases[i];
            let cx = x + (k % m.columns) as i32 * (m.tile + GAP);
            let act = Action::OpenRelease(i);
            if self.hover == Some(act) {
                self.fill(cx - 8, cy - 8, m.tile + 16, m.tile + 77, 8, 0x282828);
            }
            self.cover(a, cx, cy, m.tile, &record.cover, i + 1);
            let mut ty = cy + m.tile + 8;
            let name = &record.name;
            let available = (m.tile / 9) as usize;
            let split = if name.chars().count() > available {
                name.char_indices()
                    .take(available)
                    .filter(|(_, c)| c.is_whitespace())
                    .last()
                    .map(|(i, _)| i)
            } else {
                None
            };
            if let Some(at) = split {
                self.text(cx, ty, m.tile, 21, &name[..at], 16, 600, TEXT, 0);
                ty += 21;
            }
            self.text(
                cx,
                ty,
                m.tile,
                21,
                name[split.unwrap_or(0)..].trim(),
                16,
                600,
                TEXT,
                0,
            );
            let meta = match (year(record), m.artist) {
                ("", _) => kind(record).to_owned(),
                (v, true) => format!("{v} • {}", kind(record)),
                (v, false) => v.to_owned(),
            };
            self.label(cx, ty + 22, m.tile, 20, &meta);
            self.zone(cx - 8, cy - 8, m.tile + 16, m.tile + 77, act);
        }
    }
    fn detail_columns(&self, x: i32, y: i32, w: i32, artist: bool) {
        self.text(x + 4, y, 36, HEAD, "#", 15, 400, DIM, DT_CENTER);
        self.label(x + 46, y, 110, HEAD, tr("Titre"));
        if artist && w >= 520 {
            self.label(x + w * 57 / 100, y, 96, HEAD, tr("Album"));
        }
        self.glyph(x + w - 61, y + HEAD / 2, g::CLOCK, 16, DIM);
        self.fill(x, y + HEAD - 1, w, 1, 0, LINE);
    }

    fn detail_track(&mut self, a: &App, x: i32, y: i32, w: i32, i: usize, t: &Item) {
        let artist = a.view == View::Artist;
        let h = a.row_height() - 2;
        let current = !t.uri.is_empty() && t.uri == a.player.item.uri;
        let marked = current && crate::glass::enabled();
        let source = crate::track_menu::Source::Row(i);
        let hot = self.hover == Some(Action::TrackDots(source))
            || matches!(self.hover,Some(Action::Launch(j)|Action::Like(j)|Action::OpenArtist(j)|Action::OpenAlbum(j)) if j==i);
        let album = artist && w >= 670;
        let split = x + if album { w * 57 / 100 } else { w - 126 };
        let tx = x + if artist && !a.dense { 98 } else { 46 };
        let tw = split - tx - 12;
        if hot {
            self.fill(x, y, w, h, 5, HOVER);
            self.glyph(x + 22, y + h / 2, g::PLAY, 14, TEXT);
        } else {
            self.text(
                x + 4,
                y,
                36,
                h,
                &(i + 1).to_string(),
                15,
                400,
                if current { ACCENT } else { DIM },
                DT_CENTER,
            );
        }
        if marked {
            // En monochrome, le titre en cours reste repérable sans couleur.
            self.fill(x, y + (h - 20) / 2, 3, 20, 1, TEXT);
        }
        self.zone(x, y, w, h, Action::Launch(i));
        if artist && !a.dense {
            self.cover(a, x + 46, y + 7, 40, &t.cover, i + 1);
            if !t.album.is_empty() && (a.demo || !t.album_uri.is_empty()) {
                self.zone(x + 46, y + 7, 40, 40, Action::OpenAlbum(i));
            }
        }
        let sub = !a.dense && !t.artist.is_empty();
        self.text(
            tx,
            y + if sub { 4 } else { 0 },
            tw,
            if sub { 24 } else { h },
            &t.name,
            if a.dense { 14 } else { 16 },
            if marked { 700 } else { 500 },
            if current { ACCENT } else { TEXT },
            0,
        );
        if sub {
            if a.demo || !t.artist_uri.is_empty() {
                self.music_link([tx, y + 27, tw, 21], &t.artist, 14, Action::OpenArtist(i));
            } else {
                self.label(tx, y + 27, tw, 21, &t.artist);
            }
        }
        if album {
            let width = x + w - 136 - split;
            if a.demo || !t.album_uri.is_empty() {
                self.music_link([split, y, width, h], &t.album, 14, Action::OpenAlbum(i));
            } else {
                self.label(split, y, width, h, &t.album);
            }
        }
        let liked = a.liked(&t.uri);
        if (hot || liked) && t.uri.starts_with("spotify:track:") {
            self.icon(
                x + w - 113,
                y + h / 2,
                if liked { g::TICK } else { g::PLUS },
                17,
                Action::Like(i),
                liked,
            );
        }
        if t.uri.starts_with("spotify:track:") {
            self.track_dots(x + w - 18, y + h / 2, source, hot);
        }
        if t.duration > 0 {
            self.text(
                x + w - 92,
                y,
                52,
                h,
                &clock(t.duration),
                14,
                400,
                DIM,
                DT_RIGHT,
            );
        }
    }
}
