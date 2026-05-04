use warpui::App;

use super::*;

/// Build a `RailProjectsModel` registered as a singleton on the test app, with
/// no persisted projects and no persistence sender.
fn make_model_for_test(app: &mut App) -> warpui::ModelHandle<RailProjectsModel> {
    app.add_singleton_model(|ctx| RailProjectsModel::new(vec![], None, ctx))
}

#[test]
fn pin_then_unpin_round_trips() {
    App::test((), |mut app| async move {
        let model = make_model_for_test(&mut app);
        model.update(&mut app, |m, ctx| {
            m.pin(
                "/repos/foo".to_string(),
                "foo".to_string(),
                "blue".to_string(),
                "F".to_string(),
                ctx,
            );
            assert_eq!(m.count(), 1);
            assert_eq!(m.get("/repos/foo").unwrap().name, "foo");

            m.unpin("/repos/foo", ctx);
            assert_eq!(m.count(), 0);
            assert!(m.get("/repos/foo").is_none());
        });
    });
}

#[test]
fn pin_assigns_increasing_rail_positions() {
    App::test((), |mut app| async move {
        let model = make_model_for_test(&mut app);
        model.update(&mut app, |m, ctx| {
            m.pin("/a".into(), "a".into(), "red".into(), "A".into(), ctx);
            m.pin("/b".into(), "b".into(), "blue".into(), "B".into(), ctx);
            m.pin("/c".into(), "c".into(), "green".into(), "C".into(), ctx);

            let positions: Vec<i32> = m
                .pinned_projects()
                .iter()
                .map(|p| p.rail_position)
                .collect();
            assert_eq!(positions, vec![0, 1, 2]);
        });
    });
}

#[test]
fn rename_updates_in_place_and_emits() {
    App::test((), |mut app| async move {
        let model = make_model_for_test(&mut app);
        model.update(&mut app, |m, ctx| {
            m.pin("/x".into(), "x".into(), "blue".into(), "X".into(), ctx);
            m.rename("/x", "Project X".into(), ctx);
            assert_eq!(m.get("/x").unwrap().name, "Project X");
        });
    });
}

#[test]
fn recolor_and_set_glyph_update_in_place() {
    App::test((), |mut app| async move {
        let model = make_model_for_test(&mut app);
        model.update(&mut app, |m, ctx| {
            m.pin("/x".into(), "x".into(), "blue".into(), "X".into(), ctx);
            m.recolor("/x", "red".into(), ctx);
            m.set_glyph("/x", "🚀".into(), ctx);

            let p = m.get("/x").unwrap();
            assert_eq!(p.color, "red");
            assert_eq!(p.glyph, "🚀");
        });
    });
}

#[test]
fn reorder_moves_project_and_resequences() {
    App::test((), |mut app| async move {
        let model = make_model_for_test(&mut app);
        model.update(&mut app, |m, ctx| {
            m.pin("/a".into(), "a".into(), "red".into(), "A".into(), ctx);
            m.pin("/b".into(), "b".into(), "blue".into(), "B".into(), ctx);
            m.pin("/c".into(), "c".into(), "green".into(), "C".into(), ctx);

            // Move /c to position 0 (top of rail).
            m.reorder("/c", 0, ctx);

            let order: Vec<String> = m
                .pinned_projects()
                .iter()
                .map(|p| p.path.clone())
                .collect();
            assert_eq!(order, vec!["/c", "/a", "/b"]);

            // Positions should be 0,1,2 (densely repacked).
            let positions: Vec<i32> = m.pinned_projects().iter().map(|p| p.rail_position).collect();
            assert_eq!(positions, vec![0, 1, 2]);
        });
    });
}

#[test]
fn longest_prefix_match_picks_most_specific() {
    App::test((), |mut app| async move {
        let model = make_model_for_test(&mut app);
        model.update(&mut app, |m, ctx| {
            m.pin("/repos".into(), "monorepo".into(), "blue".into(), "M".into(), ctx);
            m.pin("/repos/inner".into(), "inner".into(), "red".into(), "I".into(), ctx);

            assert_eq!(
                m.match_pinned_project_for_path("/repos/inner/src/lib.rs"),
                Some("/repos/inner".to_string())
            );
            assert_eq!(
                m.match_pinned_project_for_path("/repos/other/src/lib.rs"),
                Some("/repos".to_string())
            );
            assert_eq!(m.match_pinned_project_for_path("/elsewhere"), None);
        });
    });
}

#[test]
fn pin_is_noop_on_duplicate_path() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|ctx| RailProjectsModel::new(vec![], None, ctx));
        model.update(&mut app, |m, ctx| {
            m.pin("/x".into(), "x".into(), "blue".into(), "X".into(), ctx);
            // Second pin on the same path should be a no-op:
            //   - count stays at 1
            //   - rail_position stays at the originally-assigned 0
            //   - name/color/glyph stay as the original (the second call's args are dropped)
            m.pin("/x".into(), "y".into(), "red".into(), "Y".into(), ctx);

            assert_eq!(m.count(), 1);
            let p = m.get("/x").unwrap();
            assert_eq!(p.name, "x");
            assert_eq!(p.color, "blue");
            assert_eq!(p.glyph, "X");
            assert_eq!(p.rail_position, 0);
        });
    });
}

#[test]
fn unpin_is_silent_for_missing_path() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|ctx| RailProjectsModel::new(vec![], None, ctx));
        model.update(&mut app, |m, ctx| {
            // Empty rail; unpin must not panic and leaves model empty.
            m.unpin("/does-not-exist", ctx);
            assert_eq!(m.count(), 0);

            // Rail with one entry; unpinning a different path is a no-op.
            m.pin("/x".into(), "x".into(), "blue".into(), "X".into(), ctx);
            m.unpin("/y", ctx);
            assert_eq!(m.count(), 1);
            assert!(m.get("/x").is_some());
        });
    });
}

#[test]
fn reorder_handles_edge_cases() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|ctx| RailProjectsModel::new(vec![], None, ctx));
        model.update(&mut app, |m, ctx| {
            m.pin("/a".into(), "a".into(), "red".into(), "A".into(), ctx);
            m.pin("/b".into(), "b".into(), "blue".into(), "B".into(), ctx);
            m.pin("/c".into(), "c".into(), "green".into(), "C".into(), ctx);

            // 1. reorder() of an unpinned path is a no-op (no panic, no state change,
            //    returns false).
            assert!(!m.reorder("/missing", 0, ctx));
            let order: Vec<String> =
                m.pinned_projects().iter().map(|p| p.path.clone()).collect();
            assert_eq!(order, vec!["/a".to_string(), "/b".into(), "/c".into()]);

            // 2. reorder() to the source's current position is a no-op (no event,
            //    no telemetry, no save churn — the bool return reflects this).
            //    /b is at position 1; reorder to 1 keeps the order intact.
            assert!(!m.reorder("/b", 1, ctx));
            let order: Vec<String> =
                m.pinned_projects().iter().map(|p| p.path.clone()).collect();
            assert_eq!(order, vec!["/a".to_string(), "/b".into(), "/c".into()]);

            // 3. reorder() with a target position past the end clamps to the last
            //    valid position (returns true since /a moves from 0 to 2).
            assert!(m.reorder("/a", 99, ctx));
            let order: Vec<String> =
                m.pinned_projects().iter().map(|p| p.path.clone()).collect();
            assert_eq!(order, vec!["/b".to_string(), "/c".into(), "/a".into()]);

            // 4. Clamped target equal to current position is also a no-op.
            //    /a is now at the last position (2); requesting 99 clamps to 2.
            assert!(!m.reorder("/a", 99, ctx));

            // 5. After all reorders, positions are densely packed 0,1,2.
            let positions: Vec<i32> =
                m.pinned_projects().iter().map(|p| p.rail_position).collect();
            assert_eq!(positions, vec![0, 1, 2]);
        });
    });
}

#[test]
fn longest_prefix_match_picks_correct_distinct_paths() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|ctx| RailProjectsModel::new(vec![], None, ctx));
        model.update(&mut app, |m, ctx| {
            // Distinct sibling paths. Each cwd should match the project whose
            // path is a true prefix; an unrelated cwd matches neither.
            m.pin("/repos/a".into(), "a".into(), "red".into(), "A".into(), ctx);
            m.pin("/repos/b".into(), "b".into(), "blue".into(), "B".into(), ctx);

            assert_eq!(
                m.match_pinned_project_for_path("/repos/a/lib.rs"),
                Some("/repos/a".to_string())
            );

            // Exact-path match.
            assert_eq!(
                m.match_pinned_project_for_path("/repos/b"),
                Some("/repos/b".to_string())
            );

            // Path matching is component-aware (Path::starts_with), so
            // "/repos/about" does NOT match "/repos/a" even though the
            // string prefix matches.
            assert_eq!(
                m.match_pinned_project_for_path("/repos/about/foo.txt"),
                None
            );
        });
    });
}

/// Pinning the filesystem root ("/") matches every absolute cwd, but a
/// more specific pinned project always wins because longest-prefix is the
/// tie-break. Empty cwd matches nothing (Path::starts_with("/") is false
/// for "").
#[test]
fn longest_prefix_match_with_root_pinned() {
    App::test((), |mut app| async move {
        let model = make_model_for_test(&mut app);
        model.update(&mut app, |m, ctx| {
            m.pin("/".into(), "everything".into(), "grey".into(), "·".into(), ctx);
            m.pin("/repos".into(), "repos".into(), "blue".into(), "R".into(), ctx);

            // /repos wins over /, since it's the longer prefix.
            assert_eq!(
                m.match_pinned_project_for_path("/repos/x/y.rs"),
                Some("/repos".to_string())
            );

            // Outside /repos, only / matches.
            assert_eq!(
                m.match_pinned_project_for_path("/etc/hosts"),
                Some("/".to_string())
            );

            // The root pin matches even bare "/".
            assert_eq!(
                m.match_pinned_project_for_path("/"),
                Some("/".to_string())
            );

            // Empty cwd: doesn't start with anything (Path::starts_with).
            assert_eq!(m.match_pinned_project_for_path(""), None);
        });
    });
}
