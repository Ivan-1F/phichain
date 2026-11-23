pub mod nonblocking;

use crate::curve_note_track::{CurveNoteTrackFrom, CurveNoteTrackTo};
use crate::event::EventOf;
use crate::illustration::{load_illustration, open_illustration};
use anyhow::Context;
use bevy::log::warn;
use bevy::prelude::{ChildOf, Commands, Entity, With, Without, World};
use phichain_chart::bpm_list::BpmPoint;
use phichain_chart::id::ProjectId;
use phichain_chart::line::Line;
use phichain_chart::project::{Project, ProjectMeta};
use phichain_chart::serialization::{PhichainChart, SerializedLine};
use std::collections::HashMap;

/// Load a project to the world using a [`Commands`]
///
/// # Resources and entities involved when loading projects
///
/// - A entity with component [Illustration] will be spawned into the world, [IllustrationAssetId] will be inserted into the world
///
/// ---
///
/// - A project entity with [`ProjectId`], [`phichain_chart::offset::Offset`] and [`ProjectMeta`] will be spawned into the world
/// - Entities with component [`phichain_chart::bpm_list::BpmPoint`] will be spawned into the world
/// - Entities with components [`Line`] and [`Note`] will be spawned into the world, with parent-child relationship
pub fn load_project(project: &Project, commands: &mut Commands) -> anyhow::Result<()> {
    let json = std::fs::read_to_string(project.path.chart_path())?;
    let chart = PhichainChart::from_json_str(&json).context("Failed to parse chart")?;
    let meta = project.path.read_meta()?;
    load(chart, meta, commands);

    if let Some(illustration_path) = project.path.illustration_path() {
        // TODO: handle error
        if let Ok(illustration) = open_illustration(illustration_path) {
            load_illustration(illustration, commands);
        }
    }

    Ok(())
}

pub fn load_line(line: SerializedLine, commands: &mut Commands, parent: Option<Entity>) -> Entity {
    let id = commands
        .spawn((line.line, line.id))
        .with_children(|parent| {
            let mut note_entities = HashMap::new();

            for note in line.notes {
                let entity = parent.spawn((note.data, note.id)).id();
                note_entities.insert(note.id, entity);
            }

            for track in line.curve_note_tracks {
                if let (Some(from), Some(to)) =
                    (note_entities.get(&track.from), note_entities.get(&track.to))
                {
                    parent.spawn((
                        track.options,
                        track.id,
                        CurveNoteTrackFrom(*from),
                        CurveNoteTrackTo(*to),
                    ));
                } else {
                    warn!("dangling curve note track detected: {:?}", track);
                }
            }
        })
        .id();

    for event in line.events {
        commands.spawn((event.data, event.id, EventOf(id)));
    }

    if let Some(parent) = parent {
        commands.entity(id).insert(ChildOf(parent));
    }

    for child in line.children {
        load_line(child, commands, Some(id));
    }

    id
}

/// Load a chart to the world using a [`Commands`]
pub(crate) fn load(chart: PhichainChart, meta: ProjectMeta, commands: &mut Commands) {
    commands.spawn((ProjectId::new(), chart.offset, meta));
    commands.spawn_batch(chart.bpm_list.into_points());

    for line in chart.lines {
        load_line(line, commands, None);
    }
}

/// Despawn everything [`load_project`] spawned
pub fn unload(world: &mut World) {
    let project: Vec<_> = world
        .query_filtered::<Entity, With<ProjectId>>()
        .iter(world)
        .collect();
    let points: Vec<_> = world
        .query_filtered::<Entity, With<BpmPoint>>()
        .iter(world)
        .collect();
    // Child lines, notes and events are despawned with their root line
    let lines: Vec<_> = world
        .query_filtered::<Entity, (With<Line>, Without<ChildOf>)>()
        .iter(world)
        .collect();
    for entity in project.into_iter().chain(points).chain(lines) {
        world.despawn(entity);
    }

    crate::illustration::unload_illustration(world);
}
