use super::test_fixtures::{database, TestUi};
use crate::config;
use rusqlite::{params, Connection};
use std::{env, fs, process::Command};

#[test]
fn browse_repeats_and_owned_details() {
    run_portable_test("app::guide_ui_tests::portable_guide_details");
}

#[test]
fn distinguish_booked_and_unresolved_simulcasts() {
    run_portable_test("app::guide_ui_tests::portable_simulcasts");
}

#[test]
fn show_a_film_request_after_its_original_one_shot_expires() {
    run_portable_test("app::guide_ui_tests::portable_expired_one_shot");
}

#[test]
fn refresh_a_rescheduled_recording_while_the_film_is_on_air() {
    run_portable_test("app::guide_ui_tests::portable_on_air");
}

#[test]
fn hd_upgrade_requires_evidence_for_the_airing() {
    run_portable_test("app::guide_ui_tests::portable_sky_mix_quality");
}

#[test]
fn scroll_a_large_guide_with_wrapped_titles() {
    run_portable_test("app::guide_ui_tests::portable_scroll_fixture");
}

#[test]
fn recording_badges_fit_beside_details_when_the_window_is_restored() {
    run_portable_test("app::guide_ui_tests::portable_compact_guide");
}

#[test]
#[ignore = "parent creates an isolated portable install"]
fn portable_compact_guide() {
    use super::scheduled::RecordingStatus;
    use eframe::egui as eg;
    let guide = config::base_dir().join("guide.db");
    database(&guide);
    let db = Connection::open(&guide).unwrap();
    db.execute_batch(
        "DELETE FROM metadata_items; DELETE FROM media_items;
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<7)
        INSERT INTO metadata_items(id,title,year,metadata_type)
          SELECT i, printf('Film %d', i), 1999, 1 FROM seq;",
    )
    .unwrap();
    let today = chrono::Utc::now().timestamp().div_euclid(86_400) * 86_400;
    db.execute(
        "INSERT INTO media_items(id,metadata_item_id,begins_at)
        SELECT id,id,?1+id FROM metadata_items",
        [today],
    )
    .unwrap();
    drop(db);
    config::save_connection(&guide, None, true).unwrap();
    let mut ui = TestUi {
        screen: Some(eg::vec2(1920.0, 1080.0)),
        ..Default::default()
    };
    ui.frames_until("seven guide cards", |app| app.rows.len() == 7);
    ui.app.poster_width_ui = 143.0;
    ui.app.rows[3].scheduled = RecordingStatus::Exact;
    ui.app.rows[5].scheduled = RecordingStatus::Exact;
    ui.app.rows[6].scheduled = RecordingStatus::Film;
    ui.app.selected_idx = Some(3);
    for width in [1920.0, 800.0, 1920.0] {
        ui.screen = Some(eg::vec2(width, 600.0));
        ui.frame(vec![]);
        ui.frame(vec![]);
        let frame = ui.frame(vec![]);
        // The selected film's preview must show the badge above the fold, too.
        let divider = width - ui.app.detail_panel_width;
        assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
            eg::Shape::Text(t) if t.galley.text()=="REC"
                && shape.clip_rect.contains(t.visual_bounding_rect().center())
                && t.visual_bounding_rect().left() > divider)));
        for idx in [3usize, 5] {
            let id = eg::Id::new(("card_sel", idx));
            let card = ui.ctx.read_response(id).expect("card inside the guide");
            assert!(
                card.rect.right() <= width - ui.app.detail_panel_width,
                "Card {idx} behind Details at {width}: {:?}",
                card.rect
            );
            assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                eg::Shape::Text(t) if t.galley.text()=="REC"
                    && shape.clip_rect.contains(t.visual_bounding_rect().center())
                    && card.rect.contains(t.visual_bounding_rect().center()))));
        }
    }
}

#[test]
#[ignore = "parent creates an isolated portable install"]
fn portable_scroll_fixture() {
    use eframe::egui as eg;
    let root = std::path::PathBuf::from(env::var_os("PEX_GUIDE_DETAILS_FIXTURE").unwrap());
    let guide = root.join("guide.db");
    database(&guide);
    let db = Connection::open(&guide).unwrap();
    let start = chrono::Utc::now().timestamp() + 60;
    db.execute_batch("
        DELETE FROM metadata_items; DELETE FROM media_items;
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<1000)
        INSERT INTO metadata_items(id,title,year,metadata_type)
          SELECT i, printf('Film %04d', i) || CASE WHEN i%7=0 THEN
             ' with a long title that wraps to several lines in the poster grid' ELSE '' END, 1999, 1 FROM seq;
    ").unwrap();
    db.execute("INSERT INTO media_items(id,metadata_item_id,begins_at) SELECT id,id,?1+id FROM metadata_items", [start]).unwrap();
    drop(db);
    config::save_connection(&guide, None, true).unwrap();
    let mut ui = TestUi::default();
    ui.frames_until("large guide", |app| app.rows.len() == 1000);
    let id = eg::Id::new(("card_sel", 999usize));
    let first = ui.ctx.read_response(id).unwrap().rect;
    assert!(first.top() > 850.0);
    ui.frame(vec![]);
    ui.frame(vec![]);
    let active = (0..1000usize)
        .filter(|idx| {
            ui.ctx
                .read_response(eg::Id::new(("card_sel", *idx)))
                .is_some()
        })
        .count();
    assert!((1..40).contains(&active));
    ui.app.scroll_to_idx = Some(999);
    ui.frames_until("scroll to last card", |app| app.scroll_to_idx.is_none());
    assert!((ui.ctx.read_response(id).unwrap().rect.top() - first.top()).abs() < 1.0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let target = loop {
        ui.frame(vec![]);
        if let Some(card) = ui.ctx.read_response(id) {
            if ui.ctx.screen_rect().contains(card.rect.center()) {
                break card.rect;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "last card stayed offscreen"
        );
    };
    ui.click(target.center());
    assert_eq!(ui.app.selected_idx, Some(999));
    ui.frame(vec![eg::Event::Key {
        key: eg::Key::ArrowLeft,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: eg::Modifiers::NONE,
    }]);
    assert_eq!(ui.app.selected_idx, Some(998));

    ui.app.poster_width_ui = 215.0;
    ui.frame(vec![]);
    assert_eq!(ui.app.grid_card_sizes[0].x, 215.0);
    ui.ctx.set_pixels_per_point(1.5);
    ui.frame(vec![]);
    assert_eq!(ui.app.grid_card_scale, (215.0, 1.5));
    ui.app.search_query = "Film 0007".into();
    ui.frame(vec![]);
    assert_eq!(ui.app.grid_rows, [vec![6]]);
    assert_eq!(ui.app.selected_idx, Some(6));
}

fn run_portable_test(test: &str) {
    let dir = tempfile::tempdir().unwrap();
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", test, "--ignored", "--nocapture"])
        .current_dir(dir.path())
        .env("PEX_GUIDE_DETAILS_FIXTURE", dir.path())
        .env("PEX_BASE_DIR", dir.path())
        .env("HOME", dir.path())
        .env("USERPROFILE", dir.path())
        .env("PEX_DISABLE_PREFETCH", "1")
        .env_remove("PEX_CONFIG")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

fn painted_airing_labels(ui: &mut TestUi) -> Vec<String> {
    ui.frame(Vec::new())
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            eframe::egui::Shape::Text(t) if t.galley.text().starts_with("Airing ") => {
                Some(t.galley.text().to_owned())
            }
            _ => None,
        })
        .collect()
}

fn assert_guide_has_no_scan_banner(ui: &mut TestUi) {
    assert!(!ui.app.show_advanced_popup);
    let frame = ui.frame(Vec::new());
    let labels: Vec<_> = frame
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            eframe::egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    assert!(labels.contains(&"Advanced."));
    for label in [
        "Retry owned scan",
        "Refresh library database",
        "Refresh recordings",
    ]
    .into_iter()
    .chain(ui.app.owned_notice.as_deref())
    .chain(ui.app.recording_notice.as_deref())
    .chain(ui.app.setup_warnings.iter().map(String::as_str))
    {
        assert!(
            !labels.contains(&label),
            "Unexpected guide message: {label}"
        );
    }
}

#[test]
#[ignore = "parent creates an isolated portable install"]
fn portable_sky_mix_quality() {
    use super::types::AiringQuality;

    let portable = std::path::PathBuf::from(env::var_os("PEX_GUIDE_DETAILS_FIXTURE").unwrap());
    let source = portable.join("source");
    fs::create_dir(&source).unwrap();
    let guide = source.join("guide.db");
    let library = source.join("library.db");
    let start = chrono::Utc::now().timestamp() + 1800;
    let repeat = start + 1800;
    for path in [&guide, &library] {
        database(path);
        Connection::open(path).unwrap().execute_batch(
            "UPDATE metadata_items SET title='Sky Mix Fixture', original_title='Sky Mix Fixture',
                year=1997, user_thumb_url=NULL;"
        ).unwrap();
    }
    {
        let db = Connection::open(&guide).unwrap();
        db.execute_batch(
            "ALTER TABLE media_items ADD COLUMN media_analysis_version INTEGER;
             DELETE FROM media_items;",
        )
        .unwrap();
        for (time, call_sign, label, number) in [
            (start, "SKYMIX", "011 SKYMIX (Sky Mix)", "011"),
            (repeat, "SKYMIX", "011 SKYMIX (Sky Mix)", "011"),
            (start + 3600, "SKYMIXHD", "141 SKYMIXHD (Sky Mix HD)", "141"),
        ] {
            let channel = serde_json::json!({
                "at:channelVcn":number, "at:channelCallSign":call_sign, "at:channelTitle":label,
            });
            db.execute(
                "INSERT INTO media_items(metadata_item_id,begins_at,width,height,media_analysis_version,extra_data)
                 VALUES(1,?1,1280,720,0,?2)", params![time,serde_json::to_vec(&channel).unwrap()]
            ).unwrap();
        }
        let db = Connection::open(&library).unwrap();
        db.execute_batch(
            r#"ALTER TABLE media_items DROP COLUMN width;
             ALTER TABLE media_items DROP COLUMN height;
             UPDATE media_items SET extra_data='{"at:channelCallSign":"SKYMIX"}';
             UPDATE media_parts SET file='/fixture/Sky Mix Fixture (1997).mkv';
             CREATE TABLE media_grabs(status INTEGER, extra_data TEXT);
             CREATE TABLE media_subscriptions(id INTEGER, extra_data TEXT);
             CREATE TABLE metadata_subscription_desired_items(sub_id INTEGER, remote_id TEXT);"#,
        )
        .unwrap();
        db.execute(
            "INSERT INTO media_grabs VALUES(0,?1)",
            [serde_json::json!({"mt:guid":"imdb://tt1234567","me:beginsAt":repeat}).to_string()],
        )
        .unwrap();
    }

    config::save_connection(&guide, Some(&library), false).unwrap();
    let mut ui = TestUi::default();
    ui.frames_until("owned SD film and booked Sky Mix repeat", |app| {
        app.rows.len() == 3
            && app
                .rows
                .iter()
                .all(|r| r.owned && r.owned_quality == super::types::OwnedQuality::Sd)
            && app
                .rows
                .iter()
                .any(|r| r.scheduled == super::scheduled::RecordingStatus::Exact)
    });
    let plain = ui
        .app
        .rows
        .iter()
        .position(|r| r.channel_raw.as_deref() == Some("SKYMIX"))
        .unwrap();
    let hd = ui
        .app
        .rows
        .iter()
        .position(|r| r.channel_raw.as_deref() == Some("SKYMIXHD"))
        .unwrap();
    assert_eq!(ui.app.rows[plain].airing_quality, AiringQuality::Sd);
    assert_eq!(ui.app.rows[hd].airing_quality, AiringQuality::Hd);
    let showings = ui.app.filtered_showings_for(plain);
    assert_eq!(showings.len(), 3);
    assert_eq!(showings[0], plain);
    assert_eq!(showings[2], hd);
    assert_eq!(ui.app.rows[showings[1]].airing_quality, AiringQuality::Sd);
    let upgrade_visible = |ui: &mut TestUi| {
        ui.frame(Vec::new())
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, eframe::egui::Shape::Text(t) if t.galley.text() == "HD ↑"))
    };
    // A card represents its earliest matching showing. The later HD airing mustn't
    // lend its upgrade badge to the earlier, unanalysed listing on channel 011.
    assert_eq!(ui.app.filtered_guide().days[0].1, [plain]);
    assert!(!upgrade_visible(&mut ui));
    let card = ui
        .ctx
        .read_response(eframe::egui::Id::new(("card_sel", plain)))
        .unwrap();
    ui.click(card.rect.center());
    ui.label("Owned SD");
    assert_eq!(painted_airing_labels(&mut ui), ["Airing SD"]);
    ui.press("Other showings (2)");
    ui.label("Scheduled to record");
    ui.label("Airing HD");
    let mut labels = painted_airing_labels(&mut ui);
    labels.sort();
    assert_eq!(labels, ["Airing HD", "Airing SD", "Airing SD"]);
    ui.press("Filters");
    ui.press("HD only");
    assert_eq!(ui.app.filtered_showings_for(hd), [hd]);
    assert_eq!(ui.app.filtered_guide().days[0].1, [hd]);
    assert!(upgrade_visible(&mut ui));

    // A second, unmeasured file means this film is no longer known to be
    // SD-only. Refresh the actual mirror and check the card and detail text.
    Connection::open(&library)
        .unwrap()
        .execute_batch(
            "INSERT INTO media_items(id, metadata_item_id) VALUES (2,1);
         INSERT INTO media_parts(id, media_item_id, file) VALUES (2,2,'/fixture/Unmeasured.mkv');",
        )
        .unwrap();
    ui.app.start_owned_scan(true);
    ui.frames_until("unmeasured alternative copy", |app| {
        !app.owned_scan_in_progress
            && app.rows[hd].owned
            && app.rows[hd].owned_quality == super::types::OwnedQuality::Unknown
    });
    ui.label("Owned");
    assert!(!upgrade_visible(&mut ui));
    ui.app.hide_owned = true;
    assert!(ui.app.filtered_guide().days.is_empty());
}

#[test]
#[ignore = "parent creates an isolated portable install"]
fn portable_simulcasts() {
    use super::scheduled::RecordingStatus;
    use super::types::AiringQuality;

    let portable = std::path::PathBuf::from(env::var_os("PEX_GUIDE_DETAILS_FIXTURE").unwrap());
    assert_eq!(config::base_dir(), portable);
    let source = portable.join("source");
    fs::create_dir(&source).unwrap();
    let guide = source.join("guide.db");
    let library = source.join("library.db");
    database(&guide);
    database(&library);

    let start = chrono::Utc::now().timestamp() + 1800;
    let repeat = start + 7200;
    let unresolved = start + 3600;
    {
        let db = Connection::open(&guide).unwrap();
        db.execute_batch(
            "ALTER TABLE media_items ADD COLUMN media_analysis_version INTEGER;
             UPDATE metadata_items SET user_thumb_url=NULL;
             DELETE FROM media_items;
             INSERT INTO metadata_items(id,title,year,metadata_type,guid)
             VALUES(2,'Unresolved Fixture',2025,1,'imdb://tt2345678');",
        )
        .unwrap();
        for (movie, time) in [(1, start), (1, repeat), (2, unresolved)] {
            for (station, number, call_sign, label, width, height) in [
                (
                    "lineup-station-sd",
                    "6",
                    "MOV4",
                    "6 MOV4 (Movie Four)",
                    720,
                    576,
                ),
                (
                    "lineup-station-hd",
                    "106",
                    "MOV4HD",
                    "106 MOV4HD (Movie Four HD)",
                    1920,
                    1080,
                ),
            ] {
                let channel = serde_json::json!({
                    "at:channelIdentifier": station, "at:channelVcn": number,
                    "at:channelCallSign": call_sign, "at:channelTitle": label,
                });
                db.execute(
                    "INSERT INTO media_items(metadata_item_id,begins_at,width,height,extra_data,media_analysis_version)
                     VALUES(?1,?2,?3,?4,?5,8)",
                    params![movie, time, width, height, channel.to_string()],
                )
                .unwrap();
            }
        }
        // This film also airs earlier on SD, outside its booked simulcast slot.
        db.execute(
            "INSERT INTO media_items(metadata_item_id,begins_at,width,height,extra_data,media_analysis_version)
             SELECT metadata_item_id,?1,width,height,extra_data,media_analysis_version
             FROM media_items WHERE metadata_item_id=2 AND width=720",
            [start],
        )
        .unwrap();
        let db = Connection::open(&library).unwrap();
        db.execute_batch(
            "CREATE TABLE media_grabs(status INTEGER, extra_data TEXT);
             CREATE TABLE media_subscriptions(id INTEGER, extra_data TEXT);
             CREATE TABLE metadata_subscription_desired_items(sub_id INTEGER, remote_id TEXT);",
        )
        .unwrap();
        // A single station serves both times. Plex encodes the label inside
        // the ID=label pair, then encodes the entire pair in the subscription.
        let known = serde_json::json!({
            "hi:guid": "imdb://tt1234567", "pr:oneShot": 1,
            "pv:airingTimes": format!("{start}%2C{repeat}"),
            "pv:airingChannels": "lineup-station-hd%3D106%2520MOV4HD%2520%2528Movie%2520Four%2520HD%2529",
        });
        let time_only = serde_json::json!({
            "hi:guid": "imdb://tt2345678", "pr:oneShot": 1,
            "pv:airingTimes": unresolved.to_string(),
        });
        db.execute(
            "INSERT INTO media_subscriptions VALUES(1,?1),(2,?2)",
            params![known.to_string(), time_only.to_string()],
        )
        .unwrap();
    }
    config::save_connection(&guide, Some(&library), false).unwrap();
    let mut ui = TestUi {
        screen: Some(eframe::egui::vec2(1360.0, 1400.0)),
        ..Default::default()
    };
    ui.frames_until("simulcast bookings", |app| {
        app.rows.len() == 7
            && app
                .rows
                .iter()
                .any(|r| r.scheduled != RecordingStatus::None)
    });
    let first_airing = std::time::UNIX_EPOCH + std::time::Duration::from_secs(start as u64);
    for row in &ui.app.rows {
        let expected = match (row.title.as_str(), row.airing_quality) {
            ("Fixture Movie", AiringQuality::Hd) => RecordingStatus::Exact,
            ("Fixture Movie", AiringQuality::Sd) => RecordingStatus::None,
            ("Unresolved Fixture", _) if row.airing == Some(first_airing) => RecordingStatus::None,
            ("Unresolved Fixture", AiringQuality::Hd | AiringQuality::Sd) => RecordingStatus::Slot,
            _ => panic!("Unexpected simulcast fixture row"),
        };
        assert_eq!(
            row.scheduled, expected,
            "{} {:?}",
            row.title, row.channel_raw
        );
    }
    ui.app.search_query = "Unresolved Fixture".into();
    ui.press("Other REC");
    ui.press("Other showings (2)");
    ui.label("Recording scheduled; channel unconfirmed");
    ui.app.search_query = "Fixture Movie".into();
    ui.press("Other REC");
    ui.press("Other showings (3)");
    ui.label("Scheduled to record");
    ui.label("Airing SD");
    ui.label("Airing HD");
    ui.app.search_query.clear();
    ui.press("Filters");
    ui.press("HD only");
    ui.label("REC");
    // Hiding the SD sibling cannot confirm the station Plex left unspecified.
    ui.label("REC?");
}

#[test]
#[ignore = "parent creates an isolated portable install"]
fn portable_on_air() {
    use super::scheduled::RecordingStatus;
    use std::time::{Duration, SystemTime};
    let root = config::base_dir().join("source");
    fs::create_dir(&root).unwrap();
    let guide = root.join("guide.db");
    let library = root.join("library.db");
    database(&guide);
    database(&library);
    let start = chrono::Utc::now().timestamp() - 1_800;
    let end = start + 7_200;
    {
        let db = Connection::open(&guide).unwrap();
        db.execute_batch(
            r#"ALTER TABLE metadata_items ADD COLUMN extra_data TEXT;
            ALTER TABLE media_items ADD COLUMN ends_at INTEGER;
            UPDATE metadata_items SET user_thumb_url=NULL,
                extra_data='{"at:subscriptionID":"42","at:subscriptionType":"movie"}';
            DELETE FROM media_items;"#,
        )
        .unwrap();
        for (time, station) in [(start, "OTHER"), (start, "SKYMIX"), (end + 3600, "OTHER")] {
            db.execute(
                "INSERT INTO media_items(metadata_item_id,begins_at,ends_at,extra_data)
                VALUES(1,?1,?1+7200,?2)",
                params![
                    time,
                    serde_json::json!({
                        "at:channelIdentifier":station, "at:channelCallSign":station
                    })
                    .to_string()
                ],
            )
            .unwrap();
        }
        let db = Connection::open(&library).unwrap();
        db.execute_batch(
            "CREATE TABLE media_grabs(status INTEGER, extra_data TEXT);
            CREATE TABLE media_subscriptions(id INTEGER, extra_data TEXT);
            CREATE TABLE metadata_subscription_desired_items(sub_id INTEGER, remote_id TEXT);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO media_subscriptions VALUES(42,?1)",
            [serde_json::json!({
                "hi:guid":"imdb://tt1234567", "pr:oneShot":"1",
                "pv:airingTimes":(start-7_200).to_string(),
                "pv:airingChannels":"skymix%3D011%2520SKYMIX%2520%2528Sky%2520Mix%2529"
            })
            .to_string()],
        )
        .unwrap();
    }
    config::save_connection(&guide, Some(&library), false).unwrap();
    let mut ui = TestUi::default();
    ui.frames_until("in-progress guide", |app| {
        !app.owned_scan_in_progress && app.rows.len() == 3
    });
    let check_card = |ui: &mut TestUi| {
        assert_eq!(ui.app.filtered_guide().days[0].1, [1]);
        assert_eq!(ui.app.rows[1].channel_raw.as_deref(), Some("SKYMIX"));
        assert_eq!(ui.app.rows[1].scheduled, RecordingStatus::Film);
        assert_eq!(ui.app.rows[0].scheduled, RecordingStatus::None);
        assert_eq!(ui.app.rows[2].scheduled, RecordingStatus::None);
        ui.label("Film REC");
    };
    check_card(&mut ui);
    ui.press("Advanced.");
    ui.press("Refresh recordings");
    ui.frames_until("refreshed while on air", |app| {
        !app.owned_scan_in_progress && app.recording_notice.is_some()
    });
    ui.press("Advanced.");
    check_card(&mut ui);
    ui.press("Film REC");
    ui.label("On air now · Recording requested for this film");

    let until = SystemTime::UNIX_EPOCH + Duration::from_secs(end as u64);
    let row = &ui.app.rows[1];
    assert!(row.on_air_at(row.airing.unwrap()));
    assert!(row.on_air_at(until - Duration::from_secs(1)));
    assert!(!row.on_air_at(until));
    assert_eq!(row.recording_at(until), RecordingStatus::None);
    let after = ui.app.filtered_guide_at(until);
    assert_eq!(after.days[0].1, [2]);
    assert!(after.scheduled_elsewhere.is_empty());

    // A channel filter must still exclude the matching station.
    ui.app.selected_channels.insert("OTHER".into());
    assert!(ui.app.filtered_guide().scheduled_elsewhere.is_empty());
    ui.app.selected_channels.clear();
    // Plex still links the film's repeats after its original booking starts.
    // With that showing present, the next one on the same channel is unbooked.
    ui.app.rows[2].guide_channel = ui.app.rows[1].guide_channel.clone();
    ui.app.rows[2].channel_raw = ui.app.rows[1].channel_raw.clone();
    Connection::open(&library)
        .unwrap()
        .execute(
            "UPDATE media_subscriptions SET extra_data=json_set(extra_data, '$.\"pv:airingTimes\"', ?1)",
            [start.to_string()],
        )
        .unwrap();
    ui.press("Advanced.");
    ui.press("Refresh recordings");
    ui.frames_until("original booking on air", |app| {
        !app.owned_scan_in_progress && app.rows[1].scheduled == RecordingStatus::Exact
    });
    assert_eq!(ui.app.rows[2].scheduled, RecordingStatus::None);
    ui.press("Advanced.");
    Connection::open(&library)
        .unwrap()
        .execute("DELETE FROM media_subscriptions", [])
        .unwrap();
    ui.press("Advanced.");
    ui.press("Refresh recordings");
    ui.frames_until("cancelled while on air", |app| {
        !app.owned_scan_in_progress
            && app
                .rows
                .iter()
                .all(|r| r.scheduled == RecordingStatus::None)
    });
}

#[test]
#[ignore = "parent creates an isolated portable install"]
fn portable_expired_one_shot() {
    use super::scheduled::RecordingStatus;
    let source = config::base_dir().join("source");
    fs::create_dir(&source).unwrap();
    let guide = source.join("guide.db");
    let library = source.join("library.db");
    database(&guide);
    database(&library);
    let now = chrono::Utc::now().timestamp();
    let first = now + 3_600;
    {
        let db = Connection::open(&guide).unwrap();
        db.execute_batch(
            r#"ALTER TABLE metadata_items ADD COLUMN extra_data BLOB;
               UPDATE metadata_items SET title='Rescheduled Film', original_title=NULL,
                   year=1984, guid='plex://movie/fixture', user_thumb_url=NULL,
                   extra_data=CAST('{"at:subscriptionID":"42","at:subscriptionType":"movie"}' AS BLOB);
               INSERT INTO metadata_items(id,title,year,metadata_type,guid,extra_data)
                   VALUES(2,'Unrelated Film',2021,1,'plex://movie/unrelated',
                       '{"at:subscriptionID":"42","at:subscriptionType":"movie"}');
               DELETE FROM media_items;"#,
        )
        .unwrap();
        for (movie, time, station) in [
            (1, first, "REWINDUK"),
            (1, first + 7_200, "REWINDUK"),
            (1, first + 86_400, "TOGETUK"),
            (2, first, "REWINDUK"),
        ] {
            db.execute(
                "INSERT INTO media_items(metadata_item_id,begins_at,extra_data) VALUES(?1,?2,?3)",
                params![
                    movie,
                    time,
                    serde_json::json!({"at:channelCallSign":station}).to_string()
                ],
            )
            .unwrap();
        }
        let db = Connection::open(&library).unwrap();
        db.execute_batch(
            "CREATE TABLE media_grabs(status INTEGER, extra_data TEXT);
             CREATE TABLE media_subscriptions(id INTEGER, extra_data TEXT);
             CREATE TABLE metadata_subscription_desired_items(sub_id INTEGER, remote_id TEXT);
             INSERT INTO metadata_subscription_desired_items VALUES(42,'plex%3A%2F%2Fmovie%2Ffixture');",
        )
        .unwrap();
        let request = serde_json::json!({
            "hi:guid":"plex://movie/fixture", "hi:title":"Rescheduled Film", "hi:year":"1984",
            "pr:oneShot":"1", "pr:startOffsetMinutes":"10",
            "pv:airingTimes": (now - 12 * 86_400).to_string(),
            "pv:airingChannels":"together%3D083%2520TOGETUK%2520%2528Together%2529"
        });
        db.execute(
            "INSERT INTO media_subscriptions VALUES(42,?1)",
            [request.to_string()],
        )
        .unwrap();
    }
    config::save_connection(&guide, Some(&library), false).unwrap();
    let mut ui = TestUi::default();
    ui.frames_until("film recording request", |app| {
        !app.owned_scan_in_progress
            && app.rows.len() == 4
            && app
                .rows
                .iter()
                .any(|r| r.scheduled == RecordingStatus::Film)
    });
    ui.app.current_range = super::DayRange::Four;
    ui.frame(vec![]);
    for row in &ui.app.rows {
        let expected = if row.channel_raw.as_deref() == Some("TOGETUK") {
            RecordingStatus::Film
        } else {
            RecordingStatus::None
        };
        assert_eq!(row.scheduled, expected, "{}", row.title);
    }
    ui.label("Film REC");
    assert_guide_has_no_scan_banner(&mut ui);

    // A recent request can still reference the old time on the same station.
    Connection::open(&library)
        .unwrap()
        .execute(
            "UPDATE media_subscriptions SET extra_data=json_set(extra_data, '$.\"pv:airingTimes\"', ?1)",
            [(first - 7_200).to_string()],
        )
        .unwrap();
    let mirror = config::local_library_db_path();
    let before = fs::read(&mirror).unwrap();
    ui.press("Advanced.");
    ui.label(&ui.app.owned_notice.clone().unwrap());
    ui.press("Refresh recordings");
    ui.frames_until("shifted airing on the requested station", |app| {
        !app.owned_scan_in_progress
            && app.rows.iter().any(|r| {
                r.channel_raw.as_deref() == Some("TOGETUK") && r.scheduled == RecordingStatus::Film
            })
            && app
                .rows
                .iter()
                .filter(|r| r.scheduled == RecordingStatus::Film)
                .count()
                == 1
    });
    ui.label(&ui.app.recording_notice.clone().unwrap());
    assert_eq!(fs::read(&mirror).unwrap(), before);
    ui.press("Advanced.");
    ui.label("Film REC");
    assert_guide_has_no_scan_banner(&mut ui);

    // When Plex supplies the replacement booking, only that showing gets REC.
    let grab = serde_json::json!({
        "mt:guid":"plex://movie/fixture", "me:beginsAt":first, "me:channelCallSign":"REWINDUK"
    });
    Connection::open(&library)
        .unwrap()
        .execute("INSERT INTO media_grabs VALUES(0,?1)", [grab.to_string()])
        .unwrap();
    ui.app.start_owned_scan(true);
    ui.frames_until("replacement DVR booking", |app| {
        app.rows
            .iter()
            .any(|r| r.scheduled == RecordingStatus::Exact)
    });
    for row in &ui.app.rows {
        let booked = row.title == "Rescheduled Film"
            && row.airing
                == Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(first as u64));
        assert_eq!(
            row.scheduled,
            if booked {
                RecordingStatus::Exact
            } else {
                RecordingStatus::None
            }
        );
    }
    ui.label("REC");

    // Cancelling the request must also work when the full copy is still fresh.
    Connection::open(&library)
        .unwrap()
        .execute_batch("DELETE FROM media_grabs; DELETE FROM media_subscriptions;")
        .unwrap();
    let mut reopened = TestUi::default();
    reopened.frames_until("startup recording refresh", |app| {
        !app.owned_scan_in_progress && app.recording_notice.is_some() && app.rows.len() == 4
    });
    assert!(reopened
        .app
        .rows
        .iter()
        .all(|r| r.scheduled == RecordingStatus::None));
    fs::rename(&library, source.join("offline.db")).unwrap();
    reopened.press("Advanced.");
    let last_refresh = reopened.app.recording_notice.clone();
    reopened.press("Refresh recordings");
    reopened.frames_until("offline recording refresh", |app| {
        !app.owned_scan_in_progress && app.advanced_feedback.is_some()
    });
    let feedback = reopened.app.advanced_feedback.clone().unwrap();
    assert!(feedback.contains("Try Refresh recordings again"));
    assert_eq!(reopened.app.recording_notice, last_refresh);
    assert!(reopened
        .app
        .rows
        .iter()
        .all(|r| r.scheduled == RecordingStatus::None));
    reopened.press("Refresh library database");
    reopened.frames_until("offline fallback", |app| !app.owned_scan_in_progress);
    let fallback = reopened.app.owned_notice.clone().unwrap();
    assert!(fallback.contains("Live library unavailable"));
    reopened.label(&fallback);
    reopened.press("Advanced.");
    assert_guide_has_no_scan_banner(&mut reopened);
    assert!(reopened
        .app
        .rows
        .iter()
        .all(|r| r.scheduled == RecordingStatus::None));
}

#[test]
#[ignore = "parent creates an isolated portable install"]
fn portable_guide_details() {
    let portable = env::var_os("PEX_GUIDE_DETAILS_FIXTURE").unwrap();
    assert_eq!(config::base_dir(), std::path::Path::new(&portable));
    assert_eq!(config::base_dir(), env::current_dir().unwrap());
    let start = chrono::Utc::now().timestamp() + 1800;
    let repeat = start + 7200;
    let source = config::base_dir().join("source");
    fs::create_dir(&source).unwrap();
    let guide = source.join("guide.db");
    let library = source.join("library.db");
    database(&guide);
    database(&library);
    let poster_key = format!(
        "{}__s",
        super::cache::url_to_cache_key("https://fixture.invalid/poster.jpg")
    );
    let poster = super::cache::poster_cache_dir().join(format!("{poster_key}.png"));
    image::RgbaImage::new(2, 3).save(&poster).unwrap();
    fs::write(
        super::prefs::hotset_manifest_path(),
        format!("{poster_key}\t{}", source.join("old-poster.png").display()),
    )
    .unwrap();
    {
        let db = Connection::open(&guide).unwrap();
        db.execute_batch("ALTER TABLE media_items ADD COLUMN media_analysis_version INTEGER;")
            .unwrap();
        db.execute(
            "UPDATE media_items SET begins_at=?1,extra_data=?2,media_analysis_version=8",
            params![start, r#"{"at:channelCallSign":"Channel One"}"#],
        )
        .unwrap();
        for (channel, width, height) in [("Channel Two", 720, 576), ("Channel Three", 1920, 1080)] {
            db.execute(
                "INSERT INTO media_items (metadata_item_id,begins_at,width,height,extra_data,media_analysis_version)
                 VALUES(1,?1,?2,?3,?4,8)",
                params![
                    repeat,
                    width,
                    height,
                    serde_json::json!({"at:channelCallSign":channel, "at:channelTitle":channel})
                        .to_string()
                ],
            )
            .unwrap();
        }
        db.execute_batch(
            "INSERT INTO metadata_items(id,title,year,metadata_type) VALUES(2,'Neighbour Fixture',2025,1);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO media_items(metadata_item_id,begins_at) VALUES(2,?1)",
            [repeat + 60],
        )
        .unwrap();
        let db = Connection::open(&library).unwrap();
        db.execute_batch(
            "CREATE TABLE media_grabs(status INTEGER, extra_data TEXT);
            CREATE TABLE media_subscriptions(id INTEGER, extra_data TEXT);
            CREATE TABLE metadata_subscription_desired_items(sub_id INTEGER, remote_id TEXT);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO media_grabs VALUES(0,?1)",
            [serde_json::json!({"mt:guid":"imdb://tt1234567","me:beginsAt":repeat,"me:channelTitle":"Channel Three"}).to_string()],
        )
        .unwrap();
        for (id, year) in [(2, 2024), (3, 2026)] {
            db.execute(
                "INSERT INTO metadata_items(id,title,year,metadata_type) VALUES(?1,'Neighbour Fixture',?2,1)",
                params![id, year],
            )
            .unwrap();
            db.execute(
                "INSERT INTO media_items(id,metadata_item_id) VALUES(?1,?1)",
                [id],
            )
            .unwrap();
            db.execute(
                "INSERT INTO media_parts(media_item_id,file) VALUES(?1,?2)",
                params![id, format!("/fixture/Neighbour ({year}).mkv")],
            )
            .unwrap();
        }
    }
    config::save_connection(&guide, Some(&library), false).unwrap();
    let mut ui = TestUi {
        screen: Some(eframe::egui::vec2(1360.0, 1400.0)),
        ..Default::default()
    };
    ui.frames_until("owned and scheduled guide", |app| {
        app.rows.len() == 4
            && app.rows.iter().all(|r| r.owned)
            && app
                .rows
                .iter()
                .any(|r| r.scheduled == super::scheduled::RecordingStatus::Exact)
    });
    let cached = ui
        .app
        .rows
        .iter()
        .filter(|row| row.key == poster_key)
        .collect::<Vec<_>>();
    assert_eq!(cached.len(), 3);
    assert!(cached.iter().all(|row| row.path.as_ref() == Some(&poster)));
    assert!(ui.app.poster_textures.contains_key(&poster_key));
    ui.press("Other REC");
    ui.press("Other showings (2)");
    ui.label("Scheduled to record");
    ui.label("Airing SD");
    let booked_channels: Vec<_> = ui
        .app
        .rows
        .iter()
        .filter(|row| row.scheduled == super::scheduled::RecordingStatus::Exact)
        .map(|row| row.channel_raw.as_deref())
        .collect();
    assert_eq!(booked_channels, [Some("Channel Three")]);
    let frame = ui.frame(Vec::new());
    let labels: Vec<_> = frame
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            eframe::egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    let count_label = |label: &str| labels.iter().filter(|&&text| text == label).count();
    assert_eq!(count_label("Scheduled to record"), 1);
    assert_eq!(count_label("Airing HD"), 2);
    assert_eq!(count_label("Airing SD"), 1);
    ui.press("Owned Details");
    ui.label("Matched by the same Plex metadata identifier.");
    ui.label("/fixture/Fixture Movie (2020).mkv");
    assert_guide_has_no_scan_banner(&mut ui);
    ui.press("Filters");
    ui.press("HD only");
    ui.label("Other showings (1)");
    let selected = ui.app.selected_idx.unwrap();
    let channels: Vec<_> = ui
        .app
        .filtered_showings_for(selected)
        .into_iter()
        .map(|i| ui.app.rows[i].channel_raw.as_deref().unwrap())
        .collect();
    assert_eq!(channels, ["Channel One", "Channel Three"]);
    ui.press("HD only");
    ui.press("Filters");
    let idx = ui
        .app
        .rows
        .iter()
        .position(|r| r.title == "Neighbour Fixture")
        .unwrap();
    let card = ui
        .ctx
        .read_response(eframe::egui::Id::new(("card_sel", idx)))
        .unwrap();
    ui.click(card.rect.center());
    ui.label("2 Plex movies match this airing.");
    assert!(painted_airing_labels(&mut ui).is_empty());
    ui.label("/fixture/Neighbour (2024).mkv");
    ui.label("/fixture/Neighbour (2026).mkv");

    // A completed path check stays on screen without re-probing the source
    // until requested, including when that source disappears between frames.
    let guide_label = format!("EPG source: {}", guide.display());
    ui.press("Advanced.");
    ui.label(&guide_label);
    fs::rename(&guide, source.join("offline.db")).unwrap();
    ui.label(&guide_label);
    ui.press("Refresh path status");
    ui.label(&format!("{guide_label} (unavailable)"));
}
