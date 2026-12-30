//! Vérifications GDI sans affichage à l'écran, sans réseau ni lecture.
use crate::platform::sys::Graphics::Gdi::*;
use crate::{
    app::{Action, App},
    engine,
    ui::Canvas,
};
use std::ptr::null_mut;

#[cfg(windows)]
#[test]
#[ignore = "Windows 11 avec composition matérielle"]
fn native_glass() {
    use crate::platform::sys::UI::WindowsAndMessaging::*;
    unsafe {
        let class = crate::ui::wide("STATIC");
        let h = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP | WS_THICKFRAME,
            0,
            0,
            900,
            640,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!h.is_null());
        let mut scene = crate::glass::Scene::new(h).expect("Création Windows Composition");
        crate::glass::enable(true);
        for (w, opacity) in [(900, 48), (900, 70), (1024, 48)] {
            let frame = crate::render::Surface::new(w, 640, |data| data.fill(0x121212)).unwrap();
            scene
                .present(
                    &frame,
                    crate::platform::sys::Foundation::RECT {
                        left: 10,
                        top: 10,
                        right: 230,
                        bottom: 400,
                    },
                    None,
                    opacity,
                )
                .expect("Mise à jour de la surface BGRA");
            let signal = scene.frame_signal().expect("signal DXGI");
            assert_eq!(
                crate::platform::sys::System::Threading::WaitForSingleObject(signal, 500),
                0
            );
        }
        // A no-redirection HWND may have an empty GDI damage region.
        // Exercise the real paint path, including the clip and the UI layer.
        let mut window = crate::Window {
            pip: Default::default(),
            pending: None,
            animation: None,
            scene: Some(scene),
            frame: None,
            slider: None,
            queue_drag: None,
            app: App::new(false),
            hits: vec![],
            hover: None,
            scale: 1.,
        };
        window.app.act(Action::Demo, 0, None);
        ValidateRect(h, std::ptr::null());
        window.paint(h);
        let (_, _, frame) = window.frame.as_ref().unwrap();
        let pixels = std::slice::from_raw_parts(frame.bits, (frame.w * frame.h) as usize);
        assert!(pixels.iter().filter(|&&px| px == 0xffffffff).count() > 500);
        assert!(window.scene.is_some());
        assert!(window.hits.iter().any(|b| b.action == Action::Play));
        window.app.web.likes.positions = (0..4000).map(|i| i % 20).collect();
        window.app.web.likes.total = 4000;
        window.app.notice.clear();
        window.app.options.glass = true;
        window.app.options.waves = crate::ripple::LIVE;
        window.app.view = crate::catalog::View::Preferences;
        crate::ripple::preview(crate::ripple::LIVE);
        assert_eq!(crate::ripple::toggle(&window.app, true), Some(true));
        window.app.view = crate::catalog::View::Likes;
        assert!(window.live_glass());
        let signal = window.scene.as_ref().unwrap().frame_signal().unwrap();
        let mut times = vec![];
        for _ in 0..90 {
            assert_eq!(
                crate::platform::sys::System::Threading::WaitForSingleObject(signal, 500),
                0
            );
            let start = std::time::Instant::now();
            window.request_region(h, crate::Redraw::Wave);
            window.paint(h);
            times.push(start.elapsed().as_micros());
            assert!(window.live_glass());
        }
        times.sort();
        println!(
            "Live DXGI hidden draw+present p50={} p95={} us",
            times[45], times[85]
        );
        for i in 1..=16 {
            window.app.page.aim(70);
            window.app.page.advance(16.);
            window.scroll_frame(h);
            window.paint(h);
            assert!(window.scene.is_some(), "presentation failed on frame {i}");
            assert!(window.hits.iter().any(|b| b.action == Action::Play));
        }
        crate::glass::enable(false);
        drop(window);
        DestroyWindow(h);
    }
}
#[cfg(windows)]
#[test]
fn frameless_client() {
    use crate::platform::sys::{
        Foundation::RECT, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
    };
    use crate::{ui::wide, Window};
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("SillageOffscreenTest");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(crate::platform::app::proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
            0,
            0,
            1120,
            732,
            null_mut(),
            null_mut(),
            instance,
            std::ptr::null(),
        );
        assert!(!h.is_null());
        let status = crate::platform::app::style_window(h);
        eprintln!("DWM corner preference status {status:#x}");
        if status >= 0 {
            use crate::platform::sys::Graphics::Dwm::{
                DwmGetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
            };
            let mut corners = 0i32;
            assert_eq!(
                DwmGetWindowAttribute(
                    h,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&mut corners as *mut i32).cast(),
                    4
                ),
                0
            );
            assert_eq!(corners, DWMWCP_ROUND);
        }
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        assert_eq!((r.right, r.bottom), (1120, 732));
        let mut window = Window {
            pip: Default::default(),
            pending: None,
            animation: None,
            scene: None,
            frame: None,
            slider: None,
            queue_drag: None,
            app: App::new(false),
            hits: vec![],
            hover: None,
            scale: 1.0,
        };
        assert_eq!(
            window.handle(h, WM_NCHITTEST, 0, 200 | (31 << 16)),
            Some(HTCAPTION as isize)
        );
        assert_eq!(
            window.handle(h, WM_NCHITTEST, 0, 1 | (120 << 16)),
            Some(HTLEFT as isize)
        );
        assert_eq!(
            window.handle(h, WM_NCHITTEST, 0, 200 | (160 << 16)),
            Some(HTCLIENT as isize)
        );
        DestroyWindow(h);
        UnregisterClassW(class.as_ptr(), instance);
    }
}

#[test]
fn seek_resolves_each_pixel_independently_of_volume() {
    let mut hit = crate::ui::Hit {
        rect: crate::platform::sys::Foundation::RECT {
            left: 100,
            right: 708,
            top: 0,
            bottom: 22,
        },
        action: Action::Seek,
    };
    assert_eq!(hit.pct(99), 0);
    assert_eq!(hit.pct(709), crate::player::SEEK_SCALE);
    for x in 100..707 {
        assert!(hit.pct(x) < hit.pct(x + 1));
    }
    hit.action = Action::Volume;
    assert_eq!(hit.pct(707), 100);
}
#[test]
fn offscreen_layouts() {
    let glass = std::env::var_os("SILLAGE_GLASS_TEST").is_some();
    crate::glass::enable(glass);
    let mut a = App::new(false);
    a.installed = true;
    a.configured = false;
    a.pins.clear();
    let dir = std::env::var_os("SILLAGE_SNAPSHOTS").map(std::path::PathBuf::from);
    for (name, act) in [
        ("setup", None),
        ("player", Some(Action::Demo)),
        ("blend-import", Some(Action::OpenBlend)),
        ("jam", Some(Action::Jam)),
        ("queue", Some(Action::Queue)),
        ("history", Some(Action::History)),
        ("filter", Some(Action::Search)),
        ("global", Some(Action::Global)),
        ("results", Some(Action::ShowResults)),
        ("track-results", Some(Action::ResultTab(1))),
        ("artist", Some(Action::OpenArtist(2))),
        ("discography", None),
        ("album", Some(Action::OpenRelease(0))),
        ("related", None),
        ("preferences", Some(Action::Preferences)),
        ("pastel", None),
        ("glass-pastel", None),
        ("auto-pastel", None),
        ("appearance", None),
        ("profile", Some(Action::ProfileMenu)),
        ("pins", Some(Action::Pins)),
        ("lists", Some(Action::Go(crate::catalog::View::Lists))),
        ("login", Some(Action::Go(crate::catalog::View::Login))),
        ("split", Some(Action::Go(crate::catalog::View::Likes))),
        ("scrolled", None),
        ("large", None),
        ("compact", Some(Action::Density)),
        ("deep", Some(Action::Density)),
    ] {
        if name == "jam" {
            a.act(Action::CloseBlend, 0, None);
        }
        if let Some(action) = act {
            a.act(action, 0, None);
        }
        if name.ends_with("pastel") {
            a.options.glass = name != "pastel";
            a.options.glass_unavailable = false;
            crate::glass::enable(a.options.glass);
            a.options.follow_cover = name == "auto-pastel";
            a.options.pastel_intensity = 60;
            a.options.pastel = Some(0xb9a7ef);
            a.sync_pastel();
            a.cover_color.advance(1000.);
        } else if name == "appearance" {
            a.options.pastel = None;
            a.options.glass = glass;
            crate::glass::enable(glass);
        }
        if name == "filter" {
            a.filter_progress = 1.0;
        }
        if name == "global" {
            a.filter_progress = 0.;
            a.show_pane(crate::panels::Pane::Now);
            a.edit("a");
            a.submit();
            a.online_tick();
            assert_eq!(a.view, crate::catalog::View::Likes);
            assert_eq!(a.popup_count(890), 5);
        }
        if name == "results" {
            use crate::player::Item;
            let results = &mut a.web.results;
            for (i, track) in a.web.likes.items.iter().take(7).enumerate() {
                results.artists.push(Item {
                    uri: format!("spotify:artist:demo{i}"),
                    name: track.artist.clone(),
                    cover: track.cover.clone(),
                    ..Default::default()
                });
                results.albums.push(Item {
                    uri: format!("spotify:album:demo{i}"),
                    name: track.album.clone(),
                    artist: track.artist.clone(),
                    album: if i % 3 == 1 { "Single" } else { "Album" }.into(),
                    cover: track.cover.clone(),
                    ..Default::default()
                });
                results.playlists.push(Item {
                    uri: format!("spotify:playlist:demo{i}"),
                    name: format!("Radio {}", track.artist),
                    artist: "Sillage".into(),
                    cover: track.cover.clone(),
                    ..Default::default()
                });
            }
        }
        if name == "pins" {
            a.clear_global();
        }
        for (w, h, scale) in [
            (850, 570, 1.0f32),
            (1120, 732, 1.),
            (1480, 870, 1.),
            (1920, 1020, 1.),
            (1100, 720, 1.25),
            (992, 680, 1.5),
        ] {
            let pw = (w as f32 * scale).round() as i32;
            let ph = (h as f32 * scale).round() as i32;
            if name == "large" {
                a.expanded = true;
                a.panel = true;
                a.left_width = 720;
                a.right_width = 345;
                a.now_scroll.jump(0);
                a.hot_handle = Some(crate::layout::Handle::Left);
            }
            if name == "compact" {
                a.hot_handle = None;
                a.expanded = false;
                a.now_scroll.jump(0);
            }
            if name == "split" {
                a.resize(crate::layout::Handle::Left, 327, w, h);
                a.resize(crate::layout::Handle::Right, w - 322, w, h);
            }
            if name == "scrolled" {
                a.expanded = true;
                a.panel = true;
                a.left_width = 420;
                a.right_width = 420;
            }
            a.page.jump(0);
            a.fit(w, h);
            if matches!(name, "related" | "discography") {
                a.page.jump(a.page.max);
                a.fit(w, h);
            }
            // Sur Mac, le style et la teinte du verre ajoutent deux rangées.
            let full = crate::os!(680, 680 + 82 + 76);
            if name == "glass-pastel" && h < full {
                a.page.jump(full - h);
                a.fit(w, h);
            }
            // Sur Mac, le style du verre décale la suite des préférences.
            if matches!(name, "preferences" | "auto-pastel") && cfg!(target_os = "macos") {
                a.page.jump(82);
            }
            if name == "appearance" {
                a.page.jump(806);
            }
            if name == "scrolled" {
                a.page.jump(crate::layout::first_row(h) + 56 * 3 - 161);
                a.now_scroll.jump(164);
                a.fit(w, h);
            }
            if name == "deep" {
                a.expanded = true;
                a.left_width = 420;
                a.right_width = 420;
                a.immersive = false;
                a.web.likes.total = 4000;
                a.web.likes.more = true;
                a.web.likes.positions = vec![crate::catalog::MISSING; 4000];
                for i in 0..20 {
                    a.web.likes.positions[3000 + i] = i;
                }
                a.hot_scroll = Some(crate::layout::Handle::Page);
                a.fit(w, h);
                a.page.jump(crate::layout::first_row(h) + 56 * 3000 - 162);
                a.fit(w, h);
            }

            unsafe {
                let dc = CreateCompatibleDC(null_mut());
                let mut info = BITMAPINFO::default();
                info.bmiHeader.biWidth = pw;
                info.bmiHeader.biHeight = -ph;
                info.bmiHeader.biSize = 40;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                let mut data = null_mut();
                let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
                assert!(!data.is_null());
                let old = SelectObject(dc, bmp);
                let mut c = Canvas {
                    dc,
                    w,
                    h,
                    scale,
                    hits: vec![],
                    hover: None,
                };
                c.draw(&a);
                c.suggestions(&a);
                if name == "blend-import" {
                    assert!(c.hits.iter().any(|b| b.action == Action::OpenBlend));
                    c.import_box(&a);
                    for action in [Action::PasteBlend, Action::SaveBlend, Action::CloseBlend] {
                        assert!(c.hits.iter().any(|b| b.action == action));
                    }
                }

                if name == "auto-pastel" {
                    assert!(c
                        .hits
                        .iter()
                        .any(|b| b.action
                            == Action::Adjust(crate::preferences::Setting::FollowCover)));
                    assert!(!c.hits.iter().any(|b| b.action == Action::PastelHue));
                    assert_eq!(
                        c.hits
                            .iter()
                            .filter(|h| matches!(
                                h.action,
                                Action::Adjust(crate::preferences::Setting::Intensity(_))
                            ))
                            .count(),
                        4
                    );
                    assert_eq!(crate::glass::pastel(), a.cover_color.current);
                    assert_ne!(a.cover_color.current, Some(0xb9a7ef));
                }
                if name == "pastel" || name == "glass-pastel" {
                    // À la plus petite taille sur Mac, le curseur passe au-dessus de la vue.
                    if cfg!(windows) || a.page.pos < 100 {
                        assert_eq!(
                            c.hits.iter().any(|b| b.action == Action::Opacity),
                            name == "glass-pastel"
                        );
                    }
                    assert_eq!(
                        c.hits
                            .iter()
                            .filter(|h| matches!(
                                h.action,
                                Action::Adjust(crate::preferences::Setting::Intensity(_))
                            ))
                            .count(),
                        if name == "glass-pastel" { 4 } else { 0 }
                    );
                    assert_eq!(crate::glass::ink(crate::ui::ACCENT), 0xb9a7ef);
                    let slider = c
                        .hits
                        .iter()
                        .find(|h| h.action == Action::PastelHue)
                        .expect("pastel slider");
                    assert_eq!(slider.pct(slider.rect.right - 1), 360);
                    assert_eq!(
                        c.hits
                            .iter()
                            .filter(|h| matches!(
                                h.action,
                                Action::Adjust(crate::preferences::Setting::Pastel(_))
                            ))
                            .count(),
                        8
                    );
                }
                if name == "results" {
                    assert!(c.hits.iter().any(|b| b.action == Action::SuggestPlay(0)));
                }
                if matches!(name, "discography" | "related") {
                    assert!(c
                        .hits
                        .iter()
                        .any(|b| matches!(b.action, Action::OpenRelease(_))));
                }
                if name == "preferences" {
                    assert!(c
                        .hits
                        .iter()
                        .any(|b| b.action == Action::Adjust(crate::preferences::Setting::Quality)));
                }
                if name == "profile" {
                    assert!(c.hits.iter().any(|b| b.action == Action::Preferences));
                }
                if name == "album" {
                    assert!(c.hits.iter().any(|b| b.action == Action::EntityArtist));
                }
                if name == "global" {
                    for action in [
                        Action::SuggestPlay(0),
                        Action::SuggestLike(0),
                        Action::ShowResults,
                    ] {
                        assert!(c.hits.iter().any(|b| b.action == action
                            && b.rect.bottom <= ((h - 111) as f32 * scale).round() as i32));
                    }
                }
                GdiFlush();
                if let Some(root) = dir.as_ref().filter(|_| {
                    std::env::var_os("SILLAGE_PASTEL_ONLY").is_none() || name.ends_with("pastel")
                }) {
                    if crate::glass::enabled() {
                        for row in
                            std::slice::from_raw_parts_mut(data.cast::<u32>(), (pw * ph) as usize)
                                .chunks_exact_mut(pw as usize)
                        {
                            // Fond gris uniforme de contrôle, après le voile à 48 %.
                            for px in row {
                                let inv = 255 - (*px >> 24);
                                *px = (*px & 0xffffff) + ((74 * inv + 127) / 255) * 0x10101;
                            }
                        }
                    }
                    let bytes =
                        std::slice::from_raw_parts(data as *const u8, (pw * ph * 4) as usize);
                    let mut file = vec![0u8; 54];
                    file[0..2].copy_from_slice(b"BM");
                    file[2..6].copy_from_slice(&(bytes.len() as u32 + 54).to_le_bytes());
                    file[10] = 54;
                    file[14..54].copy_from_slice(std::slice::from_raw_parts(
                        (&info.bmiHeader as *const BITMAPINFOHEADER).cast(),
                        40,
                    ));
                    file.extend_from_slice(bytes);
                    std::fs::write(root.join(format!("{name}-{w}.bmp")), file).unwrap();
                }
                SelectObject(dc, old);
                DeleteObject(bmp);
                DeleteDC(dc);
                if name == "blend-import" {
                    assert!(c.hits.iter().all(|b| matches!(
                        b.action,
                        Action::CloseBlend
                            | Action::SaveBlend
                            | Action::PasteBlend
                            | Action::BlendField
                    )));
                } else {
                    if name == "setup" {
                        assert!(c.hits.iter().any(|b| b.action == Action::PasteKey));
                        assert!(!c.hits.iter().any(|b| b.action == Action::Jam));
                    } else {
                        assert!(c.hits.iter().any(|b| b.action == Action::Jam));
                    }
                    for act in [Action::Minimize, Action::Maximize, Action::Quit] {
                        // Sur Mac, le système dessine ces trois boutons.
                        assert!(cfg!(not(windows)) || c.hits.iter().any(|b| b.action == act));
                    }
                }
                if name == "jam" {
                    for id in [Action::Host, Action::Join] {
                        assert!(c.hits.iter().any(|b| b.action == id));
                    }
                }
                if name == "scrolled" || name == "deep" {
                    assert!(c.hits.iter().any(|b| matches!(b.action, Action::Launch(_))));
                    assert!(c.hits.iter().any(
                        |b| b.action == Action::StartList && b.rect.top < (123. * scale) as i32
                    ));
                }
                for b in &c.hits {
                    let r = b.rect;
                    assert!(
                        r.left >= 0 && r.top >= 0 && r.right <= pw && r.bottom <= ph,
                        "{name} {:?}",
                        b.action
                    );
                    if let Action::Launch(_) = b.action {
                        assert!(r.bottom <= ((h - 111) as f32 * scale).round() as i32);
                        if name == "scrolled" {
                            assert!(r.top >= (155. * scale).round() as i32);
                        }
                    }
                }
            }
        }
        println!("{name} : {} KiB", engine::app_ram() / 1024);
    }
}

#[test]
fn dragged_dividers_keep_space_for_the_music() {
    use crate::layout::{Handle, Panes};
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    for w in [850, 890, 1024, 1048, 1120, 1400, 1920, 2560] {
        let h = 890;
        a.panel = true;
        a.expanded = true;
        a.left_width = 420;
        a.right_width = 420;
        for side in [Handle::Left, Handle::Right] {
            for n in [250, 310, 428, 600, 0, 350] {
                let x = if side == Handle::Left { n } else { w - n - 16 };
                a.resize(side, x, w, h);
                let p = Panes::at(&a, w, h);
                assert!(p.left == 87 || (295..=435).contains(&p.left));
                assert!(p.right == 0 || (280..=420).contains(&p.right));
                assert!(p.end - p.left >= 416);
                assert_eq!(p.handle(&a, p.left - 4, 120), Some(Handle::Left));
                if p.right != 0 {
                    assert_eq!(p.handle(&a, p.end + 4, 120), Some(Handle::Right));
                }
                if w >= 1400 && n == 310 {
                    assert_eq!(
                        if side == Handle::Left {
                            p.left
                        } else {
                            p.right
                        },
                        310
                    );
                }
            }
        }
    }
}

#[test]
fn independent_scroll_and_last_row() {
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    // Avec des paroles, le panneau de droite dépasse l'écran.
    a.lyrics.demo_sheet("[00:01]A\n[00:02]B");
    a.fit(1920, 1020);
    a.page.aim(120);
    for _ in 0..24 {
        a.page.advance(16.);
    }
    a.fit(1920, 1020);
    assert_eq!((a.offset, a.page.pos), (0, 120));
    assert_eq!((a.rail.pos, a.now_scroll.pos), (0, 0));
    a.slide_rail(120);
    a.now_scroll.aim(60);
    for _ in 0..24 {
        a.rail.advance(16.);
        a.now_scroll.advance(16.);
    }
    assert_eq!((a.rail.pos, a.page.pos, a.now_scroll.pos), (120, 120, 60));
    for _ in 0..2 {
        a.fit(1120, 732);
        a.page.jump(i32::MAX);
        a.fit(1120, 732);
        let last =
            crate::layout::first_row(732) + a.row_height() * a.filtered().len() as i32 - a.page.pos;
        assert_eq!(last, 732 - 111 - 12);
        assert!(a.offset + a.rows >= a.filtered().len());
        a.act(Action::Density, 0, None);
        assert_eq!(a.page.pos, 0);
    }
}

#[test]
fn continuous_drag_from_pointer_to_bounds() {
    use crate::{
        layout::{Handle, Panes, INSET},
        Window,
    };
    let mut window = Window {
        pip: Default::default(),
        pending: None,
        animation: None,
        scene: None,
        frame: None,
        slider: None,
        queue_drag: None,
        app: App::new(false),
        hits: vec![],
        hover: None,
        scale: 1.,
    };
    window.app.act(Action::Demo, 0, None);
    let (w, h) = (1920, 1020);
    for kind in [Handle::Left, Handle::Right] {
        let p = Panes::at(&window.app, w, h);
        let x = if kind == Handle::Left {
            p.left - 4
        } else {
            p.end + 4
        };
        assert_eq!(p.handle(&window.app, x, 245), Some(kind));
        window.begin_drag(kind, p, x, 245);
        let d = window.app.drag.unwrap();
        for size in (280..=420).rev().chain(280..=420) {
            let pointer = if kind == Handle::Left {
                INSET + size - 4
            } else {
                w - size - 16 + 4
            };
            window.drag_to(d, w, h, pointer, 245, true);
            let result = Panes::at(&window.app, w, h);
            assert_eq!(
                if kind == Handle::Left {
                    result.left - INSET
                } else {
                    result.right
                },
                size
            );
        }
        if kind == Handle::Right {
            window.drag_to(d, w, h, 4, 245, true);
            assert_eq!(Panes::at(&window.app, w, h).right, 420);
        } else {
            for size in 421..=1000 {
                window.drag_to(d, w, h, INSET + size - 4, 245, true);
                assert_eq!(Panes::at(&window.app, w, h).left - INSET, 420);
            }
            window.drag_to(d, w, h, w + 500, 245, true);
            let result = Panes::at(&window.app, w, h);
            assert_eq!(result.left - INSET, 420);
            assert!(result.end - result.left > 416);
            window.drag_to(d, w, h, INSET + 420 - 4, 245, true);
        }
        window.finish_drag();
    }
}

#[test]
fn sticky_likes_header_has_no_separator() {
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    a.fit(1400, 800);
    a.page.jump(crate::layout::first_row(800));
    a.fit(1400, 800);
    for glass in [false, true] {
        crate::glass::enable(glass);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let frame = crate::render::Surface::new(2800, 1600, |p| p.fill(0)).unwrap();
            let mut canvas = Canvas {
                dc: frame.dc,
                w: 1400,
                h: 800,
                scale,
                hits: vec![],
                hover: None,
            };
            canvas.draw(&a);
            unsafe {
                GdiFlush();
                if glass {
                    let p = crate::layout::Panes::at(&a, canvas.w, canvas.h);
                    let pixel = |x, y| *frame.bits.add((y * 2800 + x) as usize);
                    for x in [canvas.px(p.left), canvas.px(p.end) - 1] {
                        assert_eq!(pixel(x, canvas.px(crate::layout::TOP)), 0);
                    }
                    let bg = pixel(canvas.px(700), canvas.px(110));
                    assert!((1..255).contains(&(bg >> 24)));
                    for y in canvas.px(149)..canvas.px(155) {
                        assert_eq!(pixel(canvas.px(700), y), bg);
                    }
                } else {
                    for y in canvas.px(149)..canvas.px(155) {
                        assert_eq!(GetPixel(frame.dc, canvas.px(700), y), 0x1b1b1b);
                    }
                }
            }
        }
    }
    crate::glass::enable(false);
}
#[test]
fn glass_likes_scroll() {
    use crate::layout::{Panes, TOP};
    let (w, h) = (1920, 1020);
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    a.expanded = true;
    a.panel = true;
    a.left_width = 420;
    a.right_width = 420;
    a.web.likes.total = 4000;
    a.web.likes.positions = (0..4000).map(|i| i % 20).collect();
    a.fit(w, h);
    let p = Panes::at(&a, w, h);
    crate::glass::enable(true);
    let mut expected = Vec::new();
    for partial in [false, true] {
        let frame = crate::render::Surface::new(w, h, |px| px.fill(0)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w,
            h,
            scale: 1.,
            hits: vec![],
            hover: None,
        };
        a.reset_scroll();
        a.fit(w, h);
        c.draw(&a);
        let mut times = vec![];
        for i in 1..=64 {
            let t = std::time::Instant::now();
            a.page.jump(i * 19);
            a.fit(w, h);
            unsafe {
                if partial {
                    let save = SaveDC(c.dc);
                    IntersectClipRect(c.dc, p.left, TOP, p.end, p.bottom);
                    c.draw_region(&a, true);
                    RestoreDC(c.dc, save);
                } else {
                    c.hits.clear();
                    c.draw(&a);
                }
                GdiFlush();
            }
            if i > 4 {
                times.push(t.elapsed().as_micros());
            }
            if [1, 22, 32, 64].contains(&i) {
                let pixels = unsafe { std::slice::from_raw_parts(frame.bits, (w * h) as usize) };
                let state = (
                    pixels
                        .iter()
                        .fold(0u64, |acc, &v| acc.rotate_left(7) ^ v as u64),
                    c.hits.len(),
                );
                if partial {
                    assert_eq!(state, expected.remove(0), "frame {i}");
                } else {
                    expected.push(state);
                }
            }
        }
        times.sort_unstable();
        println!(
            "Glass 4000 partial={partial} p50={} us p95={} us",
            times[30], times[56]
        );
    }
    crate::glass::enable(false);
}
#[test]
fn four_thousand_tracks_and_resizing() {
    use crate::{
        catalog::MISSING,
        layout::{scroll_thumb, Drag, Handle, Panes},
    };
    let (w, h) = (1920, 1020);
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    a.web.likes.total = 4000;
    a.web.likes.positions = vec![MISSING; 4000];
    a.web.likes.more = true;
    for i in 0..20 {
        a.web.likes.positions[i] = i;
    }
    a.fit(w, h);
    assert_eq!(a.row_count(), 4000);
    assert_eq!(scroll_thumb(&a.page, 66, h - 114).1, 30);
    a.page.jump(i32::MAX);
    a.fit(w, h);
    assert!(a.offset > 3970);
    assert!(a.visible(0).iter().all(|&x| x == MISSING));
    assert_eq!(
        a.web.likes.next_offset(a.offset, a.rows, false, false),
        Some(3950)
    );
    a.reset_scroll();
    let target = crate::render::Surface::new(w, h, |_| {}).unwrap();
    let mut c = Canvas {
        dc: target.dc,
        w,
        h,
        scale: 1.,
        hover: None,
        hits: vec![],
    };
    for handle in [Handle::Left, Handle::Right, Handle::Page] {
        a.drag = Some(Drag { handle, delta: 0 });
        a.left_width = 420;
        a.right_width = 420;
        let mut times = vec![];
        for i in 0..45 {
            let t = std::time::Instant::now();
            let x = if handle == Handle::Left {
                300 + i * 3
            } else {
                w - 296 - i * 3
            };
            if handle == Handle::Page {
                a.page.jump(i * 12);
                a.fit(w, h);
            } else {
                a.resize(handle, x, w, h);
            }
            c.hits.clear();
            c.draw(&a);
            unsafe {
                GdiFlush();
            }
            if i >= 5 {
                times.push(t.elapsed().as_micros())
            }
            let p = Panes::at(&a, w, h);
            assert!(p.end - p.left >= 416);
        }
        times.sort_unstable();
        println!("{handle:?} p50={} us p95={} us", times[20], times[37]);
    }
}

#[test]
fn glass_controls_keep_translucent_backgrounds() {
    use crate::{layout::Panes, panels::Pane, render::Surface};
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    a.pane = Pane::Connect;
    a.panel = true;
    a.fit(1400, 890);
    crate::glass::enable(true);
    let p = Panes::at(&a, 1400, 890);
    for action in [Action::Global, Action::Join, Action::Host] {
        let frame = Surface::new(1400, 890, |v| v.fill(0)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w: 1400,
            h: 890,
            scale: 1.,
            hover: Some(action),
            hits: vec![],
        };
        c.draw(&a);
        let hit = c.hits.iter().find(|h| h.action == action).unwrap();
        unsafe {
            GdiFlush();
            let pixel = |x: i32, y: i32| *frame.bits.add((y * 1400 + x) as usize);
            let r = hit.rect;
            let alpha = pixel((r.left + r.right) / 2, r.top + 4) >> 24;
            assert!(alpha > 0 && alpha < 140, "{action:?} alpha={alpha}");
            if cfg!(windows) {
                assert_eq!(pixel(1400 - 66, 31), 0);
                assert_eq!(pixel(1400 - 66, 26), 0xffffffff);
            }
            if action != Action::Global {
                assert!(r.left >= p.end);
            }
        }
    }
    crate::glass::enable(false);
}

#[test]
#[ignore = "Mesure comparative du défilement Glass hors écran"]
fn glass_now_scroll() {
    use crate::panels::Pane;
    use std::fmt::Write;
    let (w, h) = (1920, 1020);
    crate::glass::enable(true);
    let mut sheet = String::new();
    for i in 0..180 {
        writeln!(
            sheet,
            "[{:02}:{:02}]Ligne de démonstration numéro {i} pour le défilement",
            i / 12,
            i % 12 * 5
        )
        .unwrap();
    }
    for (pane, large) in [
        (Pane::Queue, false),
        (Pane::History, false),
        (Pane::Lyrics, false),
        (Pane::Lyrics, true),
    ] {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.expanded = true;
        a.left_width = 420;
        a.right_width = 420;
        a.show_pane(pane);
        a.notice.clear();
        a.player.queue = a.player.queue.iter().cycle().take(500).cloned().collect();
        a.player.history = a.player.queue.clone();
        if pane == Pane::Lyrics {
            a.lyrics_large = large;
            a.lyrics_tick();
            a.lyrics.demo_sheet(&sheet);
            a.lyrics_tick();
            a.lyrics.manual();
        }
        a.fit(w, h);
        let mut reference = std::collections::HashMap::new();
        for partial in [false, true] {
            a.now_scroll.jump(0);
            let frame = crate::render::Surface::new(w, h, |px| px.fill(0)).unwrap();
            let mut c = Canvas {
                dc: frame.dc,
                w,
                h,
                scale: 1.,
                hits: vec![],
                hover: None,
            };
            c.draw(&a);
            let mut times = vec![];
            for i in 1..=64 {
                let t = std::time::Instant::now();
                a.now_scroll.jump(i * 19);
                a.fit(w, h);
                assert_eq!(a.now_scroll.pos, i * 19);
                if partial {
                    let r = c.now_region(&a);
                    unsafe {
                        let save = SaveDC(c.dc);
                        IntersectClipRect(c.dc, r.left, r.top, r.right, r.bottom);
                        c.draw_now_region(&a);
                        RestoreDC(c.dc, save);
                    }
                } else {
                    c.hits.clear();
                    c.draw(&a);
                }
                unsafe {
                    GdiFlush();
                }
                if i > 4 {
                    times.push(t.elapsed().as_micros());
                }
                if [1, 22, 32, 64].contains(&i) {
                    let pixels =
                        unsafe { std::slice::from_raw_parts(frame.bits, (w * h) as usize) };
                    let mut hits = c
                        .hits
                        .iter()
                        .map(|b| {
                            (
                                b.rect.top,
                                b.rect.left,
                                b.rect.bottom,
                                b.rect.right,
                                format!("{:?}", b.action),
                            )
                        })
                        .collect::<Vec<_>>();
                    hits.sort_unstable();
                    if partial {
                        let (expected, buttons): (Vec<u32>, _) = reference.remove(&i).unwrap();
                        if let Some(pos) = pixels.iter().zip(expected).position(|(&p, q)| p != q) {
                            panic!(
                                "{pane:?} large={large} frame {i}, premier pixel différent ({},{})",
                                pos % w as usize,
                                pos / w as usize
                            );
                        }
                        assert_eq!(hits, buttons, "{pane:?} large={large} frame {i}");
                    } else {
                        reference.insert(i, (pixels.to_vec(), hits));
                    }
                }
            }
            times.sort_unstable();
            println!(
                "Glass {pane:?} large={large} partial={partial} p50={} us p95={} us",
                times[30], times[56]
            );
        }
    }
    crate::glass::enable(false);
}

#[test]
#[ignore = "Lecture Web réelle avec secours local en cas de limitation"]
fn desktop_likes_startup() {
    use crate::catalog::View;
    let mut a = App::new(false);
    a.restore_layout();
    assert!(a.web.connected && !a.web.local_likes() && a.web.fallback_enabled);
    a.navigate(View::Likes);
    assert_eq!(a.view, View::Likes);
    let start = std::time::Instant::now();
    while a.web.poll().is_none() {
        assert!(start.elapsed().as_secs() < 15);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if a.web.error.is_some() {
        println!(
            "Échec de lecture, secours local actif {}",
            a.web.local_likes()
        );
    }
    assert!(a.web.likes_ready && !a.web.storage_failed && !a.web.desktop_backup);
    let n = a.row_count();
    assert!(n > 0);
    assert_eq!(n, a.web.likes.total);
    println!(
        "Titres au démarrage {n}, secours après limite {}, appels API {}, délai {:?}",
        a.web.local_likes(),
        crate::account::api_stats().0,
        crate::account::api_stats()
    );
    if a.web.local_likes() {
        let calls = crate::account::api_stats().0;
        a.web.refresh_likes();
        while a.web.poll().is_none() {
            assert!(start.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(a.row_count(), n);
        assert_eq!(crate::account::api_stats().0, calls);
        println!("Refresh pendant limitation sans requête OK");
    }
}

#[test]
#[ignore = "Vérification en lecture seule du cache Spotify Desktop sur le PC"]
fn desktop_likes_without_web() {
    use crate::{catalog::View, preferences::Setting};
    use std::time::{Duration, Instant};
    let mut a = App::new(false);
    a.web.connected = false;
    let calls = crate::account::api_stats().0;
    let frame = crate::render::Surface::new(1360, 820, |data| data.fill(0)).unwrap();
    let mut c = Canvas {
        dc: frame.dc,
        w: 1360,
        h: 820,
        scale: 1.,
        hover: None,
        hits: vec![],
    };
    c.login(&a, 280);
    assert!(c
        .hits
        .iter()
        .any(|h| h.action == Action::Adjust(Setting::DesktopLikes)));
    let start = Instant::now();
    a.act(Action::Adjust(Setting::DesktopLikes), 0, None);
    assert!(a.web.local_likes());
    assert_eq!(a.view, View::Likes);
    for pass in 0..2 {
        if pass == 1 {
            a.web.load(View::Likes, true);
        }
        while a.web.poll().is_none() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(a.web.error.is_none(), "{}", a.web.message);
        assert!(a.web.likes_ready && !a.web.likes.more);
        let items = a.items();
        let unique = items
            .iter()
            .map(|t| &t.uri)
            .collect::<std::collections::HashSet<_>>();
        let complete = items
            .iter()
            .filter(|t| {
                !t.artist.is_empty()
                    && !t.name.is_empty()
                    && !t.album.is_empty()
                    && t.duration > 0
                    && !t.cover.is_empty()
            })
            .count();
        println!(
            "pass={pass} loaded={} unique={} complete={complete} elapsed={:?}",
            items.len(),
            unique.len(),
            start.elapsed()
        );
        assert_eq!(items.len(), unique.len());
        assert_eq!(items.len(), a.row_count());
        assert!(items.windows(2).all(|p| p[0].added >= p[1].added));
        assert!(items
            .iter()
            .all(|i| crate::player::spotify_uri(&i.uri).is_some()));
        assert!(a.liked(&items.last().unwrap().uri));
        let query = items.last().unwrap().name.clone();
        let last = items.len() - 1;
        a.query = query;
        assert!(a.filtered().contains(&last));
        a.query.clear();
        assert_eq!(a.web.likes.positions.last(), Some(&last));
    }
    assert_eq!(crate::account::api_stats().0, calls);
    a.demo = true;
    c.hits.clear();
    c.draw(&a);
    assert!(c.hits.iter().any(|h| matches!(h.action, Action::Launch(_))));
    c.hits.clear();
    a.view = View::Preferences;
    a.page.pos = crate::preferences::bottom(&a) - c.h + crate::layout::FOOT;
    c.preferences(&a, 280, 1300);
    assert!(c
        .hits
        .iter()
        .any(|h| h.action == Action::Adjust(Setting::DesktopLikes)));
}

/// Images avec SILLAGE_SNAPSHOTS, dans les deux langues et les deux thèmes.
#[test]
fn update_button_fits_everywhere() {
    use crate::{render::Surface, update::Status};
    let dir = std::env::var_os("SILLAGE_SNAPSHOTS").map(std::path::PathBuf::from);
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    let states = [
        ("propose", Status::Available),
        ("recu", Status::Downloading(42)),
        ("installe", Status::Installing),
        ("echec", Status::Failed("Ton compte ne peut pas modifier Spotilight à cet endroit. Glisse-la dans un dossier à toi, puis rouvre-la.".into())),
    ];
    for (code, glass) in [("fr", false), ("fr", true), ("en", false), ("en", true)] {
        a.options.language = crate::langue::choix(Some(code));
        a.apply_language();
        a.options.glass = glass;
        crate::glass::enable(glass);
        // La fenêtre de 790 px montre 850 px logiques.
        for (w, h, scale) in [
            (850, 597, 790. / 850.),
            (900, 640, 1.),
            (1040, 700, 1.),
            (1400, 890, 1.),
        ] {
            for (name, page, state) in states.iter().map(|(n, s)| (*n, false, s)).chain([
                ("absent", false, &Status::Latest),
                ("accueil", false, &Status::Available),
                ("preferences", true, &Status::Latest),
                ("preferences-propose", true, &Status::Available),
            ]) {
                let offered = !name.ends_with("absent") && name != "preferences";
                a.updater.version = if offered { "0.14.0" } else { "" }.into();
                a.updater.status = state.clone();
                a.demo = name != "accueil";
                a.view = if page {
                    crate::catalog::View::Preferences
                } else {
                    crate::catalog::View::Likes
                };
                a.page.jump(0);
                a.fit(w, h);
                a.page.jump(if page { a.page.max } else { 0 });
                a.fit(w, h);
                let px = |n: i32| (n as f32 * scale).round() as i32;
                let frame = Surface::new(px(w), px(h), |v| v.fill(0)).unwrap();
                let mut c = Canvas {
                    dc: frame.dc,
                    w,
                    h,
                    scale,
                    hits: vec![],
                    hover: None,
                };
                c.draw(&a);
                let header = c.px(62);
                let found: Vec<_> = c
                    .hits
                    .iter()
                    .filter(|b| b.action == Action::Update)
                    .map(|b| b.rect)
                    .collect();
                assert_eq!(found.len(), usize::from(offered) + usize::from(page));
                if let Some(r) = found.iter().find(|r| r.bottom <= header) {
                    for b in &c.hits {
                        let o = b.rect;
                        assert!(
                            b.action == Action::Update
                                || o.top >= header
                                || o.right <= r.left
                                || o.left >= r.right,
                            "{:?} à {w}",
                            b.action
                        );
                    }
                }
                let Some(dir) = &dir else { continue };
                if offered && !page {
                    crate::tips::show(&mut c, &a, Action::Update);
                }
                let mut file = b"BM".to_vec();
                for n in [
                    0,
                    0,
                    54,
                    40,
                    frame.w,
                    -frame.h,
                    1 | 32 << 16,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ] {
                    file.extend_from_slice(&n.to_le_bytes());
                }
                unsafe {
                    GdiFlush();
                    let bits = std::slice::from_raw_parts(frame.bits, (frame.w * frame.h) as usize);
                    for p in bits {
                        // Fond gris derrière le verre.
                        let back = (74 * (255 - (p >> 24)) + 127) / 255 * 0x10101;
                        let p = if glass { (p & 0xffffff) + back } else { *p };
                        file.extend_from_slice(&p.to_le_bytes());
                    }
                }
                let theme = if glass { "verre" } else { "classique" };
                let name = format!("{name}-{theme}-{code}-{}.bmp", frame.w);
                std::fs::write(dir.join(name), file).unwrap();
            }
        }
    }
    crate::glass::enable(false);
}

#[test]
fn update_choice_is_saved_and_the_preview_stays_idle() {
    use crate::{preferences::Options, update::Status};
    let mut a = App::new(false);
    a.demo = true;
    assert!(a.options.updates);
    a.apply_option(crate::preferences::Setting::Updates);
    a.apply_option(crate::preferences::Setting::Reset);
    let mut options = Options::default();
    options.restore(&a.layout_value());
    assert!(!options.updates);
    options.restore(&serde_json::json!({}));
    assert!(options.updates);
    // Dans l'aperçu, un clic affiche seulement un message.
    a.updater.version = "0.14.0".into();
    a.act(Action::Update, 0, None);
    assert!(!a.notice.is_empty() && a.updater.status == Status::Idle);
    // Le message d'échec suit la langue.
    a.updater.status = Status::Failed(crate::langue::tr("Service indisponible.").into());
    a.apply_option(crate::preferences::Setting::Language(-1));
    assert_eq!(
        a.updater.status,
        Status::Failed("Service unavailable.".into())
    );
}

/// L'icône du bas à droite reste à côté de son texte, quelle que soit sa longueur.
/// Images avec SILLAGE_SNAPSHOTS.
#[test]
fn footer_icon_stays_next_to_its_text() {
    use crate::render::Surface;
    let dir = std::env::var_os("SILLAGE_SNAPSHOTS").map(std::path::PathBuf::from);
    let long = "Enceinte du salon de la maison de campagne 🎧 avec un nom interminable";
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    a.options.memory = true;
    let run = |a: &App, name: &str, scale: f32| {
        let (w, h) = (850, 570);
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let frame = Surface::new(px(w), px(h), |v| v.fill(0)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w,
            h,
            scale,
            hits: vec![],
            hover: None,
        };
        let local = name.starts_with("local");
        if a.demo {
            c.draw(a);
        } else if local {
            // Ce texte demande un lecteur connecté : seul l'état est dessiné.
            let text = crate::langue::tr("Écouter sur ce Mac");
            c.status(text, crate::icons::PC, crate::ui::DIM, true);
        } else {
            c.footer(a);
        }
        unsafe { GdiFlush() };
        let bits = unsafe { std::slice::from_raw_parts(frame.bits, (frame.w * frame.h) as usize) };
        // Colonnes encrées de la ligne d'état, dans sa moitié droite.
        let row = |y: i32| &bits[(y * frame.w) as usize..][..frame.w as usize];
        let (from, to) = (px(w / 2), px(w - 20));
        let inked: Vec<i32> = (from..to)
            .filter(|&x| {
                (px(h - 28)..px(h - 10)).any(|y| {
                    let (p, back) = (row(y)[x as usize], row(y)[from as usize]);
                    (0..3).any(|n| ((p >> (n * 8)) & 255).abs_diff((back >> (n * 8)) & 255) > 40)
                })
            })
            .collect();
        let (start, end) = (inked[0], *inked.last().unwrap());
        // L'icône finit au premier blanc de plus de 4 px logiques.
        let gap = inked
            .windows(2)
            .map(|p| ((p[1] - p[0] - 1) as f32 / scale, p[0]))
            .find(|g| g.0 > 4.)
            .unwrap();
        assert!((5. ..=9.5).contains(&gap.0), "{name} {scale} : {gap:?}");
        assert!((gap.1 - start) as f32 <= 17. * scale, "{name} {scale}");
        assert!((end - px(w - 25)).abs() <= px(3), "{name} {scale} : {end}");
        assert!(start >= px(w - 25 - 173 - 23), "{name} {scale} : {start}");
        let zone = c.hits.iter().rfind(|b| b.action == Action::Activate);
        assert_eq!(zone.is_some(), a.demo || local);
        if let Some(r) = zone.map(|b| b.rect) {
            assert!(r.left <= start && start - r.left <= px(10) && r.right > end);
        }
        if let Some(dir) = &dir {
            let top = px(h - 112);
            let mut file = b"BM".to_vec();
            let high = frame.h - top;
            for n in [0, 0, 54, 40, frame.w, -high, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
                file.extend_from_slice(&n.to_le_bytes());
            }
            for p in &bits[(top * frame.w) as usize..] {
                let back = (74 * (255 - (p >> 24)) + 127) / 255 * 0x10101;
                let glass = crate::glass::enabled();
                let p = if glass { (p & 0xffffff) + back } else { *p };
                file.extend_from_slice(&p.to_le_bytes());
            }
            std::fs::write(dir.join(format!("pied-{name}-{scale}.bmp")), file).unwrap();
        }
    };
    for code in ["fr", "en"] {
        a.options.language = crate::langue::choix(Some(code));
        a.apply_language();
        for (theme, glass, pastel) in [
            ("classique", false, None),
            ("verre", true, None),
            ("pastel", false, Some(0xb9a7ef)),
        ] {
            a.options.glass = glass;
            crate::glass::enable(glass);
            a.options.pastel = pastel;
            a.sync_pastel();
            a.cover_color.advance(1000.);
            for font in [0, 2, 3, 4, 5] {
                a.options.font = font;
                for scale in [1., 1.25, 1.5, 2.] {
                    for state in ["apercu", "local", "lecture", "appareil"] {
                        a.demo = state == "apercu";
                        a.player.active = state == "lecture";
                        a.connect.selected =
                            (state == "appareil").then(|| crate::connect::Device {
                                id: "salon".into(),
                                name: long.into(),
                                kind: "speaker".into(),
                                active: true,
                                blocked: false,
                                volume: true,
                            });
                        run(&a, &format!("{state}-{theme}-{code}-{font}"), scale);
                    }
                }
            }
        }
    }
    crate::glass::enable(false);
    crate::fonts::set_mode(0);
}

/// Le plantage de la 0.15.0 : l'aperçu ouvert par-dessus de vrais titres likés
/// gardait leurs positions, et la page lisait au-delà des vingt titres d'essai.
#[test]
fn preview_over_real_likes_scrolls_to_the_end() {
    use crate::{app::App, catalog::View, player::Item, render::Surface, ui::Canvas};
    let mut a = App::new(false);
    a.web.likes = crate::catalog::Collection {
        items: vec![Item::default(); 300],
        positions: (0..300).collect(),
        total: 300,
        fetched: 300,
        ..Default::default()
    };
    a.act(Action::Demo, 0, None);
    a.view = View::Likes;
    let (w, h) = (1100, 700);
    a.fit(w, h);
    a.page.jump(a.page.max);
    a.fit(w, h);
    let frame = Surface::new(w, h, |p| p.fill(0)).unwrap();
    let mut c = Canvas {
        dc: frame.dc,
        w,
        h,
        scale: 1.,
        hits: vec![],
        hover: None,
    };
    c.draw(&a);
    assert_eq!(a.row_count(), a.items().len());
}

/// Une ligne dont le titre a disparu reste en attente, elle ne fait rien planter.
#[test]
fn stale_positions_draw_as_missing_rows() {
    use crate::{app::App, catalog::View, render::Surface, ui::Canvas};
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    a.view = View::Likes;
    a.web.likes.positions = (0..300).collect();
    assert_eq!(a.visible(300)[19..21], [19, crate::catalog::MISSING]);
    for sort in 0..3 {
        a.sort = sort;
        a.fit(1100, 700);
        a.page.jump(a.page.max);
        a.fit(1100, 700);
        let frame = Surface::new(1100, 700, |p| p.fill(0)).unwrap();
        Canvas {
            dc: frame.dc,
            w: 1100,
            h: 700,
            scale: 1.,
            hits: vec![],
            hover: None,
        }
        .draw(&a);
    }
}

/// La grande vue peut être dessinée une image dans une fenêtre déjà réduite.
#[test]
fn every_view_survives_mini_player_sizes() {
    use crate::{app::App, catalog::View, render::Surface, ui::Canvas};
    let mut failed = vec![];
    for (w, h) in [
        (1, 1),
        (176, 56),
        (272, 60),
        (300, 112),
        (176, 400),
        (336, 514),
        (1200, 56),
        (789, 554),
    ] {
        for view in [
            View::Likes,
            View::Lists,
            View::Playlist(0),
            View::Queue,
            View::History,
            View::Pins,
            View::Results,
            View::Artist,
            View::Album,
            View::Preferences,
        ] {
            for extra in 0..4 {
                let ok = std::panic::catch_unwind(|| {
                    let mut a = App::new(false);
                    a.act(Action::Demo, 0, None);
                    a.navigate(view);
                    a.panel = extra == 1;
                    if extra == 2 {
                        a.online.focus = true;
                        a.online.text = "mer".into();
                    }
                    a.demo = extra != 3;
                    a.fit(w, h);
                    let frame = Surface::new(w, h, |p| p.fill(0)).unwrap();
                    Canvas {
                        dc: frame.dc,
                        w,
                        h,
                        scale: 1.,
                        hits: vec![],
                        hover: None,
                    }
                    .draw(&a);
                });
                if ok.is_err() {
                    failed.push((w, h, view, extra));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
