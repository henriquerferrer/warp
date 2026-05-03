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
