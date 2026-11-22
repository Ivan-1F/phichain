//! The Offset resource entity doubles as the project settings entity.
//! Project.meta mirrors the editable metadata for serialization and export.

use bevy::prelude::*;
use phichain_chart::id::ProjectId;
use phichain_chart::offset::Offset;
use phichain_chart::project::{Project, ProjectMeta};

pub struct ProjectSettingsPlugin;

impl Plugin for ProjectSettingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(
            |event: On<Insert<ProjectMeta>>,
             values: Query<&ProjectMeta, With<ProjectId>>,
             mut project: ResMut<Project>| {
                if let Ok(value) = values.get(event.entity) {
                    project.meta = value.clone();
                }
            },
        );
    }
}

fn offset_entity(world: &World) -> Option<Entity> {
    world
        .resource_entities()
        .get(world.component_id::<Offset>()?)
}

pub fn load(world: &mut World) {
    let project = world.resource::<Project>();
    let settings = (ProjectId::from_uuid(project.id), project.meta.clone());
    let entity = offset_entity(world).expect("chart loading inserts the Offset resource");
    world.entity_mut(entity).insert(settings);
}

pub fn unload(world: &mut World) {
    if let Some(entity) = offset_entity(world) {
        world
            .entity_mut(entity)
            .remove::<(ProjectId, ProjectMeta)>();
    }
}
