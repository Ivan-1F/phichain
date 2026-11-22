use super::*;
use crate::editing::history::{open_document, HistoryPlugin};
use crate::id_index::IdIndexPlugin;
use bevy::ecs::system::{RunSystemOnce, SystemState};
use egui::{Context, Modifiers, PointerButton, Pos2, RawInput, Rect};
use phichain_chart::beat::Beat;
use phichain_chart::bpm_list::BpmPoint;
use phichain_chart::curve_note_track::CurveNoteTrackOptions;
use phichain_chart::easing::Easing;
use phichain_chart::id::CurveNoteTrackId;
use phichain_chart::offset::Offset;
use phichain_chart::project::{Project, ProjectMeta, ProjectPath};
use phichain_game::bpm::BpmIndex;
use std::path::PathBuf;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((IdIndexPlugin, HistoryPlugin));
    app
}

fn frame(
    app: &mut App,
    ctx: &Context,
    events: Vec<Event>,
    draw: &mut impl FnMut(&mut World, egui::Ui),
) -> Vec<(String, Pos2)> {
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 800.0))),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                draw(app.world_mut(), ui.new_child(egui::UiBuilder::new()));
            });
        },
    );
    output.textures_delta.clear();
    app.update();
    fn collect(shape: egui::Shape, texts: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => texts.push((
                text.galley.text().into(),
                text.visual_bounding_rect().center(),
            )),
            egui::Shape::Vec(shapes) => shapes.into_iter().for_each(|shape| collect(shape, texts)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for shape in output.shapes {
        collect(shape.shape, &mut texts);
    }
    texts
}

fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn click(app: &mut App, ctx: &Context, pos: Pos2, draw: &mut impl FnMut(&mut World, egui::Ui)) {
    frame(
        app,
        ctx,
        vec![Event::PointerMoved(pos), pointer(pos, true)],
        draw,
    );
    frame(app, ctx, vec![pointer(pos, false)], draw);
    frame(app, ctx, vec![], draw);
}

fn undo(app: &mut App) {
    app.world_mut()
        .resource_scope(|world, mut history: Mut<EditorHistory>| history.undo(world));
}

fn redo(app: &mut App) {
    app.world_mut()
        .resource_scope(|world, mut history: Mut<EditorHistory>| history.redo(world));
}

fn bpm_app() -> App {
    let mut app = app();
    app.add_plugins(phichain_game::bpm::BpmPlugin)
        .insert_resource(crate::timing::ChartTime(0.0))
        .init_resource::<crate::timeline::settings::TimelineSettings>();
    app
}

fn draw_bpm_tab(world: &mut World, ui: egui::Ui) {
    world
        .run_system_once_with(crate::tab::bpm_list::bpm_list_tab, ui)
        .unwrap();
}

#[test]
fn bpm_typed_values_are_walled_by_neighbors() {
    let mut app = bpm_app();
    app.world_mut().spawn(BpmPoint::new(Beat::ZERO, 120.0));
    let entity = app
        .world_mut()
        .spawn(BpmPoint::new(Beat::from(4.0), 150.0))
        .id();
    app.world_mut().spawn(BpmPoint::new(Beat::from(8.0), 180.0));
    open_document(app.world_mut());
    let ctx = Context::default();
    let mut draw = draw_bpm_tab;
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    let pos = texts.iter().find(|(text, _)| text == "4").unwrap().1;
    click(&mut app, &ctx, pos, &mut draw);
    // Inside the wall: the value commits.
    frame(&mut app, &ctx, vec![Event::Text("6".into())], &mut draw);
    frame(&mut app, &ctx, vec![key(Key::Enter)], &mut draw);
    assert_eq!(
        app.world().get::<BpmPoint>(entity).unwrap().beat,
        Beat::from(6.0)
    );
    // Exactly the next point: discarded.
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    let pos = texts.iter().find(|(text, _)| text == "6").unwrap().1;
    click(&mut app, &ctx, pos, &mut draw);
    frame(&mut app, &ctx, vec![Event::Text("8".into())], &mut draw);
    frame(&mut app, &ctx, vec![key(Key::Enter)], &mut draw);
    assert_eq!(
        app.world().get::<BpmPoint>(entity).unwrap().beat,
        Beat::from(6.0)
    );
    // Beyond the next point: clamped to the wall and discarded.
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    let pos = texts.iter().find(|(text, _)| text == "6").unwrap().1;
    click(&mut app, &ctx, pos, &mut draw);
    frame(&mut app, &ctx, vec![Event::Text("9".into())], &mut draw);
    frame(&mut app, &ctx, vec![key(Key::Enter)], &mut draw);
    assert_eq!(
        app.world().get::<BpmPoint>(entity).unwrap().beat,
        Beat::from(6.0)
    );
    assert_eq!(
        app.world()
            .resource::<BpmIndex>()
            .points()
            .iter()
            .map(|point| point.beat)
            .collect::<Vec<_>>(),
        vec![Beat::ZERO, Beat::from(6.0), Beat::from(8.0)]
    );
    undo(&mut app);
    assert_eq!(
        app.world().get::<BpmPoint>(entity).unwrap().beat,
        Beat::from(4.0)
    );
    assert!(app.world().resource::<EditorHistory>().is_saved());
}

#[test]
fn bpm_create_uses_the_chart_playhead_with_offset_and_grid_snapping() {
    for (audio_time, offset_ms, expected_beat) in [
        (3.0, 1000.0, 4.0),
        (3.0, -1000.0, 8.0),
        (3.08, 1000.0, 4.25),
    ] {
        let mut app = bpm_app();
        app.world_mut().spawn(BpmPoint::new(Beat::ZERO, 120.0));
        let mut timing = crate::timing::Timing::new();
        timing.seek_to(audio_time);
        app.insert_resource(timing);
        // TimingPlugin supplies the offset-adjusted time shared by the timeline.
        app.world_mut().resource_mut::<crate::timing::ChartTime>().0 =
            audio_time - offset_ms / 1000.0;
        open_document(app.world_mut());
        let ctx = Context::default();
        let mut draw = draw_bpm_tab;
        let texts = frame(&mut app, &ctx, vec![], &mut draw);
        let pos = texts
            .iter()
            .find(|(text, _)| text == "New BPM Point")
            .unwrap()
            .1;
        click(&mut app, &ctx, pos, &mut draw);

        assert_eq!(
            app.world().resource::<BpmIndex>().points(),
            vec![
                BpmPoint::new(Beat::ZERO, 120.0),
                BpmPoint::new(Beat::from(expected_beat), 120.0),
            ],
            "audio time {audio_time}, offset {offset_ms} ms"
        );
    }
}

#[test]
fn bpm_create_falls_back_after_the_last_point_when_the_playhead_is_before_zero_or_occupied() {
    for chart_time in [-1.0, 0.0] {
        let mut app = bpm_app();
        app.world_mut().resource_mut::<crate::timing::ChartTime>().0 = chart_time;
        app.world_mut().spawn(BpmPoint::new(Beat::ZERO, 120.0));
        app.world_mut().spawn(BpmPoint::new(Beat::from(4.0), 150.0));
        app.world_mut().spawn(BpmPoint::new(Beat::from(8.0), 180.0));
        open_document(app.world_mut());
        let ctx = Context::default();
        let mut draw = draw_bpm_tab;
        let texts = frame(&mut app, &ctx, vec![], &mut draw);
        let pos = texts
            .iter()
            .find(|(text, _)| text == "New BPM Point")
            .unwrap()
            .1;
        click(&mut app, &ctx, pos, &mut draw);
        // Before beat 0 or on an existing point, append after the last point
        // and inherit the tempo in effect there.
        assert_eq!(
            app.world().resource::<BpmIndex>().points(),
            vec![
                BpmPoint::new(Beat::ZERO, 120.0),
                BpmPoint::new(Beat::from(4.0), 150.0),
                BpmPoint::new(Beat::from(8.0), 180.0),
                BpmPoint::new(Beat::from(9.0), 180.0),
            ],
            "chart time {chart_time}"
        );
    }
}

#[test]
fn bpm_beat_edit_onto_an_occupied_beat_is_rejected() {
    let mut app = bpm_app();
    app.world_mut().spawn(BpmPoint::new(Beat::ZERO, 120.0));
    let entity = app
        .world_mut()
        .spawn(BpmPoint::new(Beat::from(4.0), 150.0))
        .id();
    app.world_mut().spawn(BpmPoint::new(Beat::from(8.0), 180.0));
    open_document(app.world_mut());
    let ctx = Context::default();
    let mut draw = draw_bpm_tab;
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    let pos = texts.iter().find(|(text, _)| text == "4").unwrap().1;
    click(&mut app, &ctx, pos, &mut draw);
    frame(&mut app, &ctx, vec![Event::Text("8".into())], &mut draw);
    frame(&mut app, &ctx, vec![key(Key::Enter)], &mut draw);
    frame(&mut app, &ctx, vec![], &mut draw);
    assert_eq!(
        app.world().get::<BpmPoint>(entity).unwrap().beat,
        Beat::from(4.0)
    );
    assert!(app.world().resource::<EditorHistory>().is_saved());
}

#[test]
fn bpm_whole_part_dragged_onto_the_occupied_zero_beat_is_rejected() {
    let mut app = bpm_app();
    app.world_mut().spawn(BpmPoint::new(Beat::ZERO, 120.0));
    let entity = app.world_mut().spawn(BpmPoint::new(Beat::ONE, 180.0)).id();
    open_document(app.world_mut());
    let ctx = Context::default();
    let mut draw = draw_bpm_tab;
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    // The whole-part DragValue of the second row: the first "1" drawn after
    // the second "Beat" label.
    let labels: Vec<_> = texts
        .iter()
        .enumerate()
        .filter(|(_, (text, _))| text == "Beat")
        .collect();
    let pos = texts[labels[1].0 + 1..]
        .iter()
        .find(|(text, _)| text == "1")
        .unwrap()
        .1;
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(pos), pointer(pos, true)],
        &mut draw,
    );
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(pos + egui::vec2(-30.0, 0.0))],
        &mut draw,
    );
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(pos + egui::vec2(-60.0, 0.0))],
        &mut draw,
    );
    // The drag tries to reach the occupied zero beat and is rejected: the
    // document keeps the last valid value instead of snapping to the removed
    // clamp lower bound (1 / i32::MAX).
    assert_eq!(app.world().get::<BpmPoint>(entity).unwrap().beat, Beat::ONE);
    frame(
        &mut app,
        &ctx,
        vec![pointer(pos + egui::vec2(-60.0, 0.0), false)],
        &mut draw,
    );
    assert_eq!(app.world().get::<BpmPoint>(entity).unwrap().beat, Beat::ONE);
    assert!(app.world().resource::<EditorHistory>().is_saved());
}

#[test]
fn bpm_whole_part_drag_is_walled_before_the_next_point() {
    let mut app = bpm_app();
    app.world_mut().spawn(BpmPoint::new(Beat::ZERO, 120.0));
    let entity = app
        .world_mut()
        .spawn(BpmPoint::new(Beat::from(4.0), 150.0))
        .id();
    app.world_mut().spawn(BpmPoint::new(Beat::from(8.0), 180.0));
    open_document(app.world_mut());
    let ctx = Context::default();
    let mut draw = draw_bpm_tab;
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    // The whole-part DragValue of the middle row: the first "4" drawn after
    // the second "Beat" label.
    let labels: Vec<_> = texts
        .iter()
        .enumerate()
        .filter(|(_, (text, _))| text == "Beat")
        .collect();
    let pos = texts[labels[1].0 + 1..]
        .iter()
        .find(|(text, _)| text == "4")
        .unwrap()
        .1;
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(pos), pointer(pos, true)],
        &mut draw,
    );
    // Whole-part drag speed is 1 beat per pixel. egui only reports drags past
    // a 6px threshold, so the first move jumps against the wall at beat 8 and
    // every step up to it must keep the document at beat 4.
    for dx in [7.0, 6.0, 5.0, 4.0] {
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerMoved(pos + egui::vec2(dx, 0.0))],
            &mut draw,
        );
        assert_eq!(
            app.world().get::<BpmPoint>(entity).unwrap().beat,
            Beat::from(4.0)
        );
    }
    // Dragging back down into the wall commits a value strictly inside it.
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(pos + egui::vec2(2.0, 0.0))],
        &mut draw,
    );
    let inside = app.world().get::<BpmPoint>(entity).unwrap().beat;
    assert!(inside > Beat::from(4.0) && inside < Beat::from(8.0));
    frame(
        &mut app,
        &ctx,
        vec![pointer(pos + egui::vec2(2.0, 0.0), false)],
        &mut draw,
    );
    assert_eq!(app.world().get::<BpmPoint>(entity).unwrap().beat, inside);
    assert_eq!(
        app.world()
            .resource::<BpmIndex>()
            .points()
            .iter()
            .map(|point| point.beat)
            .collect::<Vec<_>>(),
        vec![Beat::ZERO, inside, Beat::from(8.0)]
    );
    undo(&mut app);
    assert_eq!(
        app.world().get::<BpmPoint>(entity).unwrap().beat,
        Beat::from(4.0)
    );
    assert!(app.world().resource::<EditorHistory>().is_saved());
}

#[test]
fn project_fields_preview_commit_and_cancel_through_the_same_component_history() {
    let mut app = app();
    app.insert_resource(Offset(0.0))
        .insert_resource(Project {
            path: ProjectPath(PathBuf::new()),
            meta: ProjectMeta {
                name: "Original".into(),
                ..Default::default()
            },
            id: uuid::Uuid::new_v4(),
        })
        .add_plugins(crate::editing::project_settings::ProjectSettingsPlugin);
    crate::editing::project_settings::load(app.world_mut());
    open_document(app.world_mut());
    let ctx = Context::default();
    let mut draw = |world: &mut World, ui: egui::Ui| {
        world
            .run_system_once_with(crate::tab::chart_basic_setting::chart_basic_setting_tab, ui)
            .unwrap();
    };
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    let pos = texts.iter().find(|(text, _)| text == "Original").unwrap().1;
    click(&mut app, &ctx, pos, &mut draw);
    let mut select_all = key(Key::A);
    if let Event::Key { modifiers, .. } = &mut select_all {
        modifiers.command = true;
    }
    frame(&mut app, &ctx, vec![select_all], &mut draw);
    frame(&mut app, &ctx, vec![Event::Text("Chart".into())], &mut draw);
    frame(
        &mut app,
        &ctx,
        vec![Event::Text(" title".into())],
        &mut draw,
    );
    assert_eq!(app.world().resource::<Project>().meta.name, "Chart title");
    frame(&mut app, &ctx, vec![key(Key::Enter)], &mut draw);
    assert!(!app.world().resource::<EditorHistory>().has_gesture());
    undo(&mut app);
    assert_eq!(app.world().resource::<Project>().meta.name, "Original");
    redo(&mut app);
    assert_eq!(app.world().resource::<Project>().meta.name, "Chart title");
    click(&mut app, &ctx, pos, &mut draw);
    frame(&mut app, &ctx, vec![Event::Text("!".into())], &mut draw);
    frame(&mut app, &ctx, vec![key(Key::Escape)], &mut draw);
    assert_eq!(app.world().resource::<Project>().meta.name, "Chart title");

    let entity = app
        .world_mut()
        .query_filtered::<Entity, With<ProjectMeta>>()
        .single(app.world())
        .unwrap();
    app.world_mut()
        .run_system_once(move |mut edits: Edits| {
            edits.once("offset", move |commands| {
                commands.entity(entity).insert(Offset(125.0));
            });
        })
        .unwrap();
    assert_eq!(*app.world().resource::<Offset>(), Offset(125.0));
    undo(&mut app);
    assert_eq!(*app.world().resource::<Offset>(), Offset(0.0));
    redo(&mut app);
    assert_eq!(*app.world().resource::<Offset>(), Offset(125.0));
    let old_id = app.world().resource::<Project>().id;
    crate::editing::history::close_document(app.world_mut());
    crate::editing::project_settings::unload(app.world_mut());
    app.world_mut().remove_resource::<Offset>();
    assert!(app
        .world()
        .resource::<crate::id_index::IdIndex>()
        .entity(old_id)
        .is_none());
    assert!(app.world().resource::<EditorHistory>().is_saved());

    let new_id = uuid::Uuid::new_v4();
    app.world_mut().resource_mut::<Project>().id = new_id;
    app.insert_resource(Offset(-42.0));
    crate::editing::project_settings::load(app.world_mut());
    open_document(app.world_mut());
    assert_eq!(
        app.world()
            .resource::<crate::id_index::IdIndex>()
            .entity(new_id),
        Some(entity)
    );
    assert_eq!(app.world().get::<Offset>(entity), Some(&Offset(-42.0)));
    assert!(!app.world().resource::<EditorHistory>().has_gesture());
}

#[test]
fn easing_handles_follow_screen_axes_and_record_the_release_movement() {
    use crate::ui::widgets::easing::EasingGraph;
    for inverse in [false, true] {
        for mirror in [false, true] {
            let mut app = app();
            let original = Easing::Custom {
                x1: 0.25,
                y1: 0.25,
                x2: 0.75,
                y2: 0.75,
            };
            let entity = app
                .world_mut()
                .spawn((
                    CurveNoteTrackId::new(),
                    CurveNoteTrackOptions {
                        curve: original,
                        ..Default::default()
                    },
                ))
                .id();
            open_document(app.world_mut());
            let ctx = Context::default();
            let graph = Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(200.0, 200.0));
            let mut draw = |world: &mut World, mut ui: egui::Ui| {
                let options = world.get::<CurveNoteTrackOptions>(entity).unwrap().clone();
                let mut state: SystemState<Edits> = SystemState::new(world);
                state
                    .get_mut(world)
                    .unwrap()
                    .component(entity, &options, "curve")
                    .edit(&mut ui, "graph", |ui, options| {
                        ui.add(
                            EasingGraph::new(&mut options.curve)
                                .rect(graph)
                                .inverse(inverse)
                                .mirror(mirror),
                        );
                    });
                state.apply(world);
            };
            let point = if inverse {
                egui::pos2(if mirror { 0.75 } else { 0.25 }, 0.75)
            } else {
                egui::pos2(0.25, if mirror { 0.25 } else { 0.75 })
            };
            let pos = graph.min + point.to_vec2() * graph.size();
            frame(&mut app, &ctx, vec![], &mut draw);
            frame(
                &mut app,
                &ctx,
                vec![Event::PointerMoved(pos), pointer(pos, true)],
                &mut draw,
            );
            frame(
                &mut app,
                &ctx,
                vec![Event::PointerMoved(pos + egui::vec2(20.0, 0.0))],
                &mut draw,
            );
            let release = pos + egui::vec2(40.0, 20.0);
            frame(
                &mut app,
                &ctx,
                vec![Event::PointerMoved(release), pointer(release, false)],
                &mut draw,
            );
            let curve = app
                .world()
                .get::<CurveNoteTrackOptions>(entity)
                .unwrap()
                .curve;
            let Easing::Custom { x1, y1, .. } = curve else {
                unreachable!()
            };
            let expected = if inverse {
                (0.15, if mirror { 0.05 } else { 0.45 })
            } else {
                (0.45, if mirror { 0.35 } else { 0.15 })
            };
            assert!(
                (x1 - expected.0).abs() < 0.0001,
                "{inverse} {mirror}: {curve:?}"
            );
            assert!(
                (y1 - expected.1).abs() < 0.0001,
                "{inverse} {mirror}: {curve:?}"
            );
            assert!(!app.world().resource::<EditorHistory>().has_gesture());
            undo(&mut app);
            assert_eq!(
                app.world()
                    .get::<CurveNoteTrackOptions>(entity)
                    .unwrap()
                    .curve,
                original
            );
            assert!(app.world().resource::<EditorHistory>().is_saved());
            redo(&mut app);
            assert_eq!(
                app.world()
                    .get::<CurveNoteTrackOptions>(entity)
                    .unwrap()
                    .curve,
                curve
            );
        }
    }
}

#[test]
fn easing_parameter_drag_forms_one_edit_for_steps_and_elastic() {
    use crate::ui::widgets::easing::EasingParameter;
    for original in [Easing::Steps { count: 4 }, Easing::Elastic { omega: 20.0 }] {
        let mut app = app();
        let entity = app
            .world_mut()
            .spawn((
                CurveNoteTrackId::new(),
                CurveNoteTrackOptions {
                    curve: original,
                    ..Default::default()
                },
            ))
            .id();
        open_document(app.world_mut());
        let ctx = Context::default();
        let rect = std::cell::Cell::new(Rect::NOTHING);
        let mut draw = |world: &mut World, mut ui: egui::Ui| {
            let options = world.get::<CurveNoteTrackOptions>(entity).unwrap().clone();
            let mut state: SystemState<Edits> = SystemState::new(world);
            rect.set(
                state
                    .get_mut(world)
                    .unwrap()
                    .component(entity, &options, "parameter")
                    .edit(&mut ui, "parameter", |ui, options| {
                        ui.add(EasingParameter(&mut options.curve))
                    })
                    .inner
                    .rect,
            );
            state.apply(world);
        };
        frame(&mut app, &ctx, vec![], &mut draw);
        let pos = rect.get().center();
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerMoved(pos), pointer(pos, true)],
            &mut draw,
        );
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerMoved(pos + egui::vec2(10.0, 0.0))],
            &mut draw,
        );
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerMoved(pos + egui::vec2(20.0, 0.0))],
            &mut draw,
        );
        frame(
            &mut app,
            &ctx,
            vec![pointer(pos + egui::vec2(20.0, 0.0), false)],
            &mut draw,
        );
        assert_ne!(
            app.world()
                .get::<CurveNoteTrackOptions>(entity)
                .unwrap()
                .curve,
            original
        );
        undo(&mut app);
        assert_eq!(
            app.world()
                .get::<CurveNoteTrackOptions>(entity)
                .unwrap()
                .curve,
            original
        );
        assert!(app.world().resource::<EditorHistory>().is_saved());
    }
}

fn timeline_resources(app: &mut App) {
    app.insert_resource(crate::timeline::settings::TimelineSettings {
        zoom: 0.5,
        ..Default::default()
    })
    .insert_resource(crate::timing::ChartTime(0.0))
    .insert_resource(crate::tab::timeline::TimelineViewport(
        bevy::math::Rect::from_corners(Vec2::ZERO, Vec2::new(600.0, 800.0)),
    ))
    .insert_resource(phichain_game::audio::AudioDuration(
        std::time::Duration::from_secs(60),
    ))
    .add_plugins((
        phichain_game::event::EventIndexPlugin,
        phichain_game::bpm::BpmPlugin,
    ));
    app.world_mut().spawn(BpmPoint::new(Beat::ZERO, 120.0));
}

#[test]
fn event_inspector_switches_mode_immediately_and_keeps_separate_edits() {
    use phichain_chart::event::{LineEvent, LineEventKind, LineEventValue};
    let mut app = app();
    timeline_resources(&mut app);
    app.add_plugins(crate::tab::inspector::InspectorPlugin);
    let original = LineEvent {
        kind: LineEventKind::X,
        start_beat: Beat::ONE,
        end_beat: Beat::from(3.0),
        value: LineEventValue::constant(123.0),
    };
    let entity = app
        .world_mut()
        .spawn((original, crate::selection::Selected))
        .id();
    open_document(app.world_mut());
    let ctx = Context::default();
    let mut draw = |world: &mut World, ui| {
        world
            .run_system_once_with(crate::tab::inspector::inspector_ui_system, ui)
            .unwrap();
    };
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    let value = texts.iter().find(|(text, _)| text == "123").unwrap().1;
    click(&mut app, &ctx, value, &mut draw);
    frame(&mut app, &ctx, vec![Event::Text("234".into())], &mut draw);
    let texts = frame(&mut app, &ctx, vec![], &mut draw);
    let transition = texts
        .iter()
        .find(|(text, _)| text == t!("tab.inspector.single_event.transition").as_ref())
        .unwrap()
        .1;
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(transition), pointer(transition, true)],
        &mut draw,
    );
    let texts = frame(&mut app, &ctx, vec![pointer(transition, false)], &mut draw);
    assert!(texts
        .iter()
        .any(|(text, _)| text == t!("tab.inspector.single_event.end_value").as_ref()));
    assert_eq!(
        app.world().get::<LineEvent>(entity).unwrap().value,
        LineEventValue::transition(234.0, 234.0, Easing::Linear)
    );
    undo(&mut app);
    assert_eq!(
        app.world().get::<LineEvent>(entity).unwrap().value,
        LineEventValue::constant(234.0)
    );
    undo(&mut app);
    assert_eq!(*app.world().get::<LineEvent>(entity).unwrap(), original);
    assert!(app.world().resource::<EditorHistory>().is_saved());
}

#[test]
fn event_timeline_applies_handle_edits_and_undo_restores_the_range() {
    use crate::timeline::TimelineContext;
    use phichain_chart::event::{LineEvent, LineEventKind, LineEventValue};
    let mut app = app();
    timeline_resources(&mut app);
    app.add_message::<crate::timeline::click::TimelineClick>()
        .add_message::<crate::timing::SeekTo>();
    let line = app
        .world_mut()
        .spawn(phichain_chart::line::Line::default())
        .id();
    app.insert_resource(crate::selection::SelectedLine(line));
    let original = LineEvent {
        kind: LineEventKind::X,
        start_beat: Beat::ONE,
        end_beat: Beat::from(3.0),
        value: LineEventValue::constant(123.0),
    };
    let entity = app
        .world_mut()
        .spawn((original, phichain_game::event::EventOf(line)))
        .id();
    open_document(app.world_mut());
    let ctx = Context::default();
    let mut state: SystemState<TimelineContext> = SystemState::new(app.world_mut());
    let timeline = state.get_mut(app.world_mut()).unwrap();
    let y = timeline.beat_to_y(original.end_beat);
    let target_y = timeline.beat_to_y(Beat::from(4.0));
    let pos = egui::pos2(60.0, y + 2.0);
    let end = egui::pos2(60.0, target_y + 2.0);
    let event_timeline = app
        .world_mut()
        .spawn((
            crate::timeline::event::EventTimeline,
            crate::timeline::target::TimelineOf(line),
        ))
        .id();
    let mut draw = |world: &mut World, mut ui: egui::Ui| {
        let ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 800.0))),
        );
        world
            .run_system_cached_with(
                crate::timeline::event::event_timeline_ui,
                (ui, event_timeline),
            )
            .unwrap();
    };
    frame(&mut app, &ctx, vec![], &mut draw);
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(pos), pointer(pos, true)],
        &mut draw,
    );
    frame(&mut app, &ctx, vec![Event::PointerMoved(end)], &mut draw);
    frame(&mut app, &ctx, vec![pointer(end, false)], &mut draw);
    assert_eq!(
        app.world().get::<LineEvent>(entity).unwrap().end_beat,
        Beat::from(4.0)
    );
    assert_eq!(
        app.world().get::<LineEvent>(entity).unwrap().start_beat,
        Beat::ONE
    );
    undo(&mut app);
    assert_eq!(*app.world().get::<LineEvent>(entity).unwrap(), original);
    assert!(app.world().resource::<EditorHistory>().is_saved());
}
