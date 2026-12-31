//! Queue hints, marks, clear prompt and add status (TestBackend at the spec sizes).

use std::path::PathBuf;
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use roock::app::{App, Panel, add_status};
use roock::audio::queue::AddReport;
use roock::config::Config;
use roock::types::{PlayState, TrackInfo};
use roock::ui::{self, theme::Theme};

const SIZES: [(u16, u16); 3] = [(110, 32), (80, 24), (50, 15)];

fn app() -> App {
    let mut app = App::new(Config::default());
    app.audio_ok = true;
    app.queue.items = (0..12)
        .map(|i| TrackInfo {
            path: PathBuf::from(format!("/music/song {i}.flac")),
            title: format!("Song {i}"),
            artist: Some("deroock".into()),
            duration: Some(Duration::from_secs(200)),
            ..Default::default()
        })
        .collect();
    app.queue.current = Some(2);
    app.now_playing = app.queue.items.get(2).cloned();
    app.play_state = PlayState::Playing;
    app
}

fn rows(app: &App, w: u16, h: u16) -> (Vec<String>, ratatui::buffer::Buffer) {
    let theme = Theme::by_name("aura");
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| ui::draw_with_theme(f, app, &theme)).unwrap();
    let buf = term.backend().buffer().clone();
    let rows = (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect())
        .collect();
    (rows, buf)
}

#[test]
fn listening_hint_row_shows_queue_key_without_hitting_volume() {
    let app = app();
    for (w, h) in SIZES {
        let (rows, _) = rows(&app, w, h);
        let ctx = format!("{w}x{h}");
        let row = rows
            .iter()
            .find(|r| r.contains("VOL 70%"))
            .unwrap_or_else(|| panic!("{ctx}: no volume\n{}", rows.join("\n")));
        assert!(row.contains("Shift+Tab Queue"), "{ctx}: {row}");
        assert!(row.contains("Space Play"), "{ctx}: {row}");
        assert!(
            !row.contains('…'),
            "{ctx}: hints cut instead of dropped: {row}"
        );
        let hints_end = row.find("Shift+Tab Queue").unwrap() + "Shift+Tab Queue".len();
        assert!(hints_end < row.find("VOL 70%").unwrap(), "{ctx}: {row}");
        match w {
            110 => assert!(
                row.contains("T Theme") && row.contains("N Next"),
                "{ctx}: {row}"
            ),
            80 => assert!(
                row.contains("Tab Library") && !row.contains("T Theme"),
                "{row}"
            ),
            _ => assert!(row.contains("? Help") && !row.contains("N Next"), "{row}"),
        }
    }
}

#[test]
fn queue_focus_footer_lists_queue_keys() {
    let mut app = app();
    app.focus = Panel::Queue;
    for (w, h) in SIZES {
        let (rows, _) = rows(&app, w, h);
        let footer = &rows[h as usize - 1];
        let ctx = format!("{w}x{h}: {footer}");
        for k in ["[d] Remove", "[c] Mark", "[u] Undo", "[C] Clear"] {
            assert!(footer.contains(k), "{ctx}");
        }
        if w >= 80 {
            assert!(footer.contains("[K/J] Move"), "{ctx}");
        }
        assert!(!footer.contains("[O] Open"), "{ctx}");
    }
    // Other panels keep the global hints.
    app.focus = Panel::Visualizer;
    let (rows, _) = rows(&app, 80, 24);
    assert!(rows[23].contains("[O] Open"), "{}", rows[23]);
}

#[test]
fn marked_queue_items_render_with_check_and_count() {
    let mut app = app();
    app.focus = Panel::Queue;
    app.queue_cursor = 0;
    for i in [2, 3] {
        app.queue_marks.insert(app.queue.items[i].path.clone());
    }
    let theme = Theme::by_name("aura");
    for (w, h) in SIZES {
        let (rows, buf) = rows(&app, w, h);
        let ctx = format!("{w}x{h}");
        let song3 = rows.iter().position(|r| r.contains("Song 3"));
        let song3 = song3.unwrap_or_else(|| panic!("{ctx}\n{}", rows.join("\n")));
        assert!(rows[song3].contains("✓ Song 3"), "{ctx}: {}", rows[song3]);
        let x = rows[song3]
            .find("✓")
            .map(|b| rows[song3][..b].chars().count());
        let cell = &buf[(x.unwrap() as u16, song3 as u16)];
        assert_eq!(cell.fg, theme.accent, "{ctx}: marked rows use the accent");
        let song2 = rows.iter().find(|r| r.contains("✓▶Song 2"));
        assert!(
            song2.is_some(),
            "{ctx}: marked current row\n{}",
            rows.join("\n")
        );
        let footer = &rows[h as usize - 1];
        assert!(footer.contains("[c] Mark ✓2"), "{ctx}: {footer}");
        assert!(footer.contains("[C] Clear"), "{ctx}: {footer}");
        if w >= 80 {
            assert!(rows.iter().any(|r| r.contains("✓2 marked")), "{ctx}");
        }
    }
}

#[test]
fn clear_prompt_and_status_text() {
    let mut app = app();
    app.focus = Panel::Queue;
    app.confirm_clear = true;
    for (w, h) in SIZES {
        let (rows, _) = rows(&app, w, h);
        let all = rows.join("\n");
        assert!(
            all.contains("Clear queue: remove 11 songs"),
            "{w}x{h}\n{all}"
        );
        if w >= 80 {
            assert!(all.contains("keep the playing track? (y/n)"), "{w}x{h}");
        }
    }
    app.confirm_clear = false;
    app.status = Some(add_status(
        AddReport {
            added: 12,
            already: 3,
            moved: 0,
        },
        2,
        false,
    ));
    let (rows, _) = rows(&app, 110, 32);
    assert!(
        rows.iter()
            .any(|r| r.contains("› Added 12 songs to queue · 3 already queued · 2 skipped")),
        "{}",
        rows.join("\n")
    );
}

#[test]
fn add_status_wording() {
    let r = |added, already, moved| AddReport {
        added,
        already,
        moved,
    };
    assert_eq!(add_status(r(1, 0, 0), 0, false), "Added 1 song to queue");
    assert_eq!(add_status(r(2, 0, 0), 0, true), "Added 2 songs up next");
    assert_eq!(
        add_status(r(0, 1, 1), 0, true),
        "Moved 1 up next · 1 already queued"
    );
    assert_eq!(
        add_status(r(3, 0, 2), 4, true),
        "Added 3 songs up next · moved 2 up next · 4 skipped"
    );
    assert_eq!(
        add_status(r(0, 5, 0), 0, false),
        "Nothing added · 5 already queued"
    );
}
