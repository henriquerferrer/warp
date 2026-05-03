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
