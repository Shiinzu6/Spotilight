use crate::langue::tr;
use crate::{app::App, catalog::View, player::Item};

pub struct Location {
    view: View,
    playlist: Option<String>,
    entity: Option<Item>,
    more_tracks: bool,
    all_releases: bool,
    release_filter: u8,
    scroll: i32,
    query: String,
    sort: u8,
}

impl App {
    pub fn location(&self) -> Location {
        Location {
            view: self.view,
            playlist: match self.view {
                View::Playlist(i) => self.web.lists.items.get(i).map(|v| v.uri.clone()),
                _ => None,
            },
            entity: matches!(self.view, View::Artist | View::Album)
                .then(|| self.web.entity.clone()),
            more_tracks: self.more_tracks,
            all_releases: self.all_releases,
            release_filter: self.release_filter,
            scroll: self.page.pos,
            query: self.query.clone(),
            sort: self.sort,
        }
    }
    pub fn return_to(&mut self, location: Location) {
        let view = if let Some(uri) = location.playlist {
            self.web
                .lists
                .items
                .iter()
                .position(|v| v.uri == uri)
                .map_or(View::Lists, View::Playlist)
        } else {
            location.view
        };
        self.navigate(view);
        if let Some(item) = location.entity {
            self.load_detail(item);
            if !self.demo {
                self.online.detail_scroll = Some(location.scroll);
            }
            self.more_tracks = location.more_tracks;
            self.all_releases = location.all_releases;
            self.release_filter = location.release_filter;
        }
        self.query = location.query;
        self.filter_progress = if self.query.is_empty() { 0. } else { 1. };
        self.sort = location.sort;
        self.page.pos = location.scroll;
        self.page.target = location.scroll;
    }
    pub fn is_current_detail(&self, uri: &str) -> bool {
        matches!(self.view, View::Artist | View::Album)
            && self.web.entity.uri == uri
            && self.online.detail_next.is_none()
    }
    pub fn open_track_page(&mut self, item: Option<Item>, artist: bool) {
        let Some(mut item) = item else { return };
        if !self.demo
            && (item.artist_uri.is_empty() || item.album_uri.is_empty())
            && !item.uri.is_empty()
        {
            if let Some(other) = [
                &self.web.results,
                &self.web.tracks,
                &self.web.likes,
                &self.web.detail,
            ]
            .into_iter()
            .flat_map(|c| &c.items)
            .find(|v| {
                v.uri == item.uri
                    && if artist {
                        !v.artist_uri.is_empty()
                    } else {
                        !v.album_uri.is_empty()
                    }
            }) {
                item = other.clone();
            }
        }
        let name = if artist {
            item.artist.clone()
        } else {
            item.album.clone()
        };
        let mut uri = if artist {
            item.artist_uri.clone()
        } else {
            item.album_uri.clone()
        };
        if self.demo && uri.is_empty() {
            uri = format!("spotify:{}:{name}", if artist { "artist" } else { "album" });
        }
        if uri.is_empty() {
            self.tell(if artist {
                tr("Artiste indisponible pour ce titre.")
            } else {
                tr("Album indisponible pour ce titre.")
            });
            return;
        }
        self.open_detail(Item {
            uri,
            name,
            album: if artist {
                String::new()
            } else {
                "Album".into()
            },
            cover: if artist { String::new() } else { item.cover },
            artist: item.artist,
            artist_uri: item.artist_uri,
            album_uri: item.album_uri,
            ..Default::default()
        });
    }
    pub fn open_detail(&mut self, item: Item) {
        if !self.demo && !self.web.connected {
            self.go(View::Login);
            return;
        }
        let view = if item.uri.starts_with("spotify:artist:") {
            View::Artist
        } else if item.uri.starts_with("spotify:album:") {
            View::Album
        } else {
            return;
        };
        if self.view != view || item.uri != self.web.entity.uri {
            self.previous.push(self.location());
            self.forward.clear();
        }
        self.navigate(view);
        self.load_detail(item);
    }
    pub fn load_detail(&mut self, item: Item) {
        self.online.detail_scroll = None;
        self.web.entity = item;
        self.web.detail = Default::default();
        self.web.releases.clear();
        self.web.credits.clear();
        self.online.detail_error.clear();
        self.online.detail_loading = !self.demo;
        if !self.demo {
            self.online.detail_next = Some(self.web.entity.uri.clone());
            return;
        }
        let entity = &mut self.web.entity;
        if self.view == View::Artist {
            self.web.releases = self
                .web
                .likes
                .items
                .iter()
                .take(7)
                .enumerate()
                .map(|(i, t)| Item {
                    name: t.album.clone(),
                    artist: entity.name.clone(),
                    added: (2026 - i).to_string(),
                    uri: format!("spotify:album:{}", t.album),
                    artist_uri: entity.uri.clone(),
                    album: "Album".into(),
                    ..Default::default()
                })
                .collect();
        } else {
            entity.added = "2026-03-19".into();
            self.web.credits = vec![
                "© 2026 Studio Sillage".into(),
                "℗ 2026 Studio Sillage".into(),
            ];
            self.web.releases = self
                .web
                .likes
                .items
                .iter()
                .filter(|t| t.album != entity.name)
                .take(7)
                .map(|t| Item {
                    name: t.album.clone(),
                    artist: entity.artist.clone(),
                    uri: format!("spotify:album:{}", t.album),
                    album: "Album".into(),
                    added: "2025".into(),
                    ..Default::default()
                })
                .collect();
        }
        for source in self.web.likes.items.iter().take(10) {
            let mut t = source.clone();
            t.artist = entity.artist.clone();
            if self.view == View::Album {
                t.album = entity.name.clone();
            }
            self.web.detail.items.push(t);
        }
        self.web.detail.total = self.web.detail.items.len();
        self.web.detail.fetched = self.web.detail.total;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action::*;
    #[test]
    fn browse_artist_album_and_back() {
        let mut a = App::new(false);
        a.act(Demo, 0, None);
        a.act(OpenArtist(2), 0, None);
        assert_eq!(a.view, View::Artist);
        assert_eq!(a.web.entity.name, "Mira & Lune");
        a.act(OpenRelease(1), 0, None);
        assert_eq!(a.view, View::Album);
        let album = a.web.entity.name.clone();
        a.act(NavBack, 0, None);
        assert_eq!(a.web.entity.name, "Mira & Lune");
        a.act(NavNext, 0, None);
        assert_eq!(a.web.entity.name, album);
        a.act(EntityArtist, 0, None);
        assert_eq!(a.view, View::Artist);
        a.act(Launch(1), 0, None);
        assert_eq!(a.player.item.artist, "Mira & Lune");
    }
}
