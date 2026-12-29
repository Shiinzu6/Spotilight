use crate::langue::{a_traduire, tr, trc};
use crate::platform::sys::Graphics::Gdi::DT_CENTER;
use crate::{
    app::{Action::*, App},
    catalog::Collection,
    icons as g,
    layout::TOP,
    player::Item,
    ui::{Canvas, ACCENT, BG, DIM, HOVER, TEXT},
};
const TABS: [(&str, i32); 5] = [
    (a_traduire("Tout"), 54),
    (a_traduire("Titres"), 62),
    (a_traduire("Albums"), 72),
    (a_traduire("Artistes"), 78),
    (a_traduire("Playlists"), 82),
];
pub fn group(c: &Collection, k: u8) -> &[Item] {
    match k {
        1 => &c.items,
        2 => &c.albums,
        3 => &c.artists,
        4 => &c.playlists,
        _ => &[],
    }
}
pub fn count(a: &App) -> usize {
    let c = &a.web.results;
    if a.online.tab == 0 {
        (1..=4).map(|k| group(c, k).len()).sum()
    } else {
        group(c, a.online.tab).len()
    }
}
// Keep the first matches stable when another page of tracks arrives.
fn entries(c: &Collection, tab: u8) -> impl Iterator<Item = (u8, usize)> + '_ {
    [
        (1, 0, 1),
        (3, 0, 1),
        (1, 1, 6),
        (2, 0, 2),
        (4, 0, 1),
        (3, 1, 10),
        (2, 2, 10),
        (4, 1, 10),
        (1, 6, usize::MAX),
        (3, 10, usize::MAX),
        (2, 10, usize::MAX),
        (4, 10, usize::MAX),
    ]
    .into_iter()
    .filter(move |&(k, _, _)| tab == 0 || k == tab)
    .flat_map(move |(k, start, end)| (start..end.min(group(c, k).len())).map(move |i| (k, i)))
}
pub fn visible_tracks(a: &App, extra: usize) -> Vec<usize> {
    entries(&a.web.results, a.online.tab)
        .skip(a.offset)
        .take(a.rows + extra)
        .filter_map(|(k, i)| (k == 1).then_some(i))
        .collect()
}
pub fn covers(c: &Collection, tab: u8, offset: usize, limit: usize) -> impl Iterator<Item = &str> {
    entries(c, tab)
        .skip(offset)
        .take(limit)
        .map(|(k, i)| group(c, k)[i].cover.as_str())
}
fn pad(width: i32) -> i32 {
    (width / 22).clamp(12, 58)
}
fn tabs(width: i32) -> ([(i32, i32); 5], i32) {
    let p = pad(width);
    let (mut x, mut y) = (p, 15);
    let coords = TABS.map(|(_, w)| {
        if x + w > width - p {
            x = p;
            y += 40;
        }
        let pos = (x, y);
        x += w + 8;
        pos
    });
    (coords, TOP + y + 48)
}
pub fn bottom(a: &App, width: i32) -> i32 {
    tabs(width).1
        + 80 * count(a) as i32
        + if a.online.tab == 0 { 52 } else { 20 }
        + if a.web.results.cursors[a.online.tab.max(1) as usize].is_some() {
            56
        } else {
            0
        }
}
impl Canvas {
    pub fn results_page(&mut self, a: &App, left: i32, end: i32) {
        let width = end - left;
        let (coords, start) = tabs(width);
        let x = left + pad(width);
        let w = end - 2 * pad(width) - left;
        let tab = a.online.tab;
        let c = &a.web.results;
        for (k, ((label, bw), (dx, dy))) in TABS.into_iter().zip(coords).enumerate() {
            let act = ResultTab(k as u8);
            let active = tab == k as u8;
            self.fill(
                left + dx,
                TOP + dy,
                bw,
                33,
                16,
                if active {
                    TEXT
                } else if self.hover == Some(act) {
                    0x444444
                } else {
                    HOVER
                },
            );
            self.text(
                left + dx,
                TOP + dy,
                bw,
                33,
                tr(label),
                14,
                500,
                if active { BG } else { TEXT },
                DT_CENTER,
            );
            self.zone(left + dx, TOP + dy, bw, 33, act);
        }
        let key = tab.max(1) as usize;
        if c.cursors[key].is_some() {
            let y = start + 80 * count(a) as i32 + if tab == 0 { 40 } else { 8 } - a.page.pos;
            if a.online.failed_page[key] {
                self.button(x + w / 2 - 80, y, 160, tr("Réessayer"), RetryPage, false);
            } else {
                self.text(x, y, w, 38, tr("Chargement…"), 14, 500, DIM, DT_CENTER);
            }
        } else if count(a) == 0 {
            let msg = if a.online.waiting {
                tr("Recherche en cours…")
            } else if !a.online.error.is_empty() {
                &a.online.error
            } else {
                tr("Aucun résultat dans cette catégorie.")
            };
            self.text(x, start + 40, w, 44, msg, 16, 600, DIM, DT_CENTER);
            if !a.online.error.is_empty() {
                self.button(
                    x + w / 2 - 65,
                    start + 94,
                    130,
                    tr("Réessayer"),
                    Refresh,
                    false,
                );
            }
            return;
        }
        self.clipped(left, start, width, self.h - 111 - start, |s| {
            for (pos, (k, i)) in entries(c, tab).enumerate().skip(a.offset).take(a.rows) {
                let t = &group(c, k)[i];
                let featured = tab == 0 && pos == 0;
                let top =
                    start + pos as i32 * 80 + if tab == 0 && pos > 0 { 32 } else { 0 } - a.page.pos;
                let height = if featured { 104 } else { 80 };
                let y = top + height / 2;
                let play = if k == 1 {
                    SuggestPlay(i)
                } else {
                    ResultPlay(k, i)
                };
                let open = if k == 1 || k == 4 {
                    play
                } else {
                    ResultOpen(k, i)
                };
                let source = crate::track_menu::Source::Search(i);
                let hot = s.hover == Some(open)
                    || k == 1
                        && s.hover.is_some_and(|action| {
                            [Like(i), OpenArtist(i), TrackDots(source)].contains(&action)
                        });
                if featured || hot {
                    s.fill(
                        x,
                        top,
                        w,
                        height,
                        6,
                        if featured && hot { 0x353535 } else { HOVER },
                    );
                }
                s.zone(x, top, w, height, open);
                let n = if featured {
                    72
                } else if w < 440 {
                    50
                } else {
                    64
                };
                let ax = if tab == 1 {
                    s.text(
                        x,
                        y - 16,
                        42,
                        32,
                        &(i + 1).to_string(),
                        15,
                        400,
                        DIM,
                        DT_CENTER,
                    );
                    x + 48
                } else {
                    x + 12
                };
                if k == 3 && (a.demo || a.library.loaded(&t.cover)) {
                    crate::render::picture(
                        s.dc,
                        s.rect(ax, y - n / 2, n, n),
                        s.px(n / 2),
                        a.library.get(&t.cover, i),
                    );
                } else {
                    s.cover(a, ax, y - n / 2, n, &t.cover, i);
                }
                let label = match k {
                    1 => trc("genre|Titre"),
                    2 if t.album.eq_ignore_ascii_case("single") => tr("Single"),
                    2 => tr("Album"),
                    3 => tr("Artiste"),
                    _ => tr("Playlist"),
                };
                let detail = if featured && k != 3 && !t.artist.is_empty() {
                    format!("{label} • {}", t.artist)
                } else if k == 3 {
                    String::new()
                } else {
                    t.artist.clone()
                };
                let tx = ax + n + if featured { 18 } else { 12 };
                let right = x + w;
                let badge = !featured && w >= 414;
                let bx = right - (w / 4).clamp(132, 294);
                let tw = (if badge {
                    bx - 10
                } else if featured && k == 1 {
                    right - 138
                } else if k == 1 {
                    right - 78
                } else {
                    right - 54
                }) - tx;
                s.text(
                    tx,
                    if detail.is_empty() { y - 15 } else { y - 26 },
                    tw,
                    30,
                    &t.name,
                    if featured { 22 } else { 16 },
                    if featured { 700 } else { 500 },
                    if t.uri == a.player.item.uri && !t.uri.is_empty() {
                        ACCENT
                    } else {
                        TEXT
                    },
                    0,
                );
                if !detail.is_empty() {
                    s.text(tx, y + 2, tw, 23, &detail, 14, 400, DIM, 0);
                    if k == 1 && !t.artist_uri.is_empty() {
                        s.zone(tx, y + 2, tw, 23, OpenArtist(i));
                    }
                }
                if badge {
                    let bw = label.len() as i32 * 6 + 14;
                    s.fill(bx, y - 9, bw, 18, 3, 0x303030);
                    s.text(bx, y - 9, bw, 18, label, 12, 700, DIM, DT_CENTER);
                }
                if k == 1 {
                    let liked = a.liked(&t.uri);
                    s.icon(
                        right - if featured { 119 } else { 55 },
                        y,
                        if liked { g::TICK } else { g::PLUS },
                        18,
                        Like(i),
                        liked,
                    );
                    if t.uri.starts_with("spotify:track:") {
                        s.track_dots(right - 20, y, source, hot);
                    }
                }
                if featured {
                    s.play(
                        right - if k == 1 { 66 } else { 40 },
                        y,
                        48,
                        play,
                        true,
                        true,
                    );
                } else if k == 4 {
                    s.icon(right - 24, y, g::PLAY, 17, play, false);
                } else if k != 1 {
                    s.icon(right - 24, y, g::FORWARD, 16, open, false);
                }
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_pages_keep_exact_indices() {
        let c = Collection {
            items: vec![Item::default(); 21],
            artists: vec![Item::default(); 3],
            albums: vec![Item::default(); 4],
            playlists: vec![Item::default(); 2],
            ..Default::default()
        };
        assert_eq!(entries(&c, 0).count(), 30);
        for k in 1..=4 {
            assert!(entries(&c, k).eq((0..group(&c, k).len()).map(|i| (k, i))));
        }
        assert!(tabs(320).1 > tabs(880).1);
    }
}
