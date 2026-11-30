use crate::hotkey::{Hotkey, HotkeyContext, HotkeyExt};
use crate::identifier::Identifier;
use crate::notification::{ToastsExt, ToastsStorage};
use crate::telemetry::PushTelemetry;
use bevy::ecs::system::{BoxedSystem, RunSystemError};
use bevy::prelude::*;
use indexmap::IndexMap;
use phichain_game::GameSet;
use serde_json::json;

pub type ActionIdentifier = Identifier;

// TODO: hold action's name
pub struct RegisteredAction {
    system: BoxedSystem,
    pub enable_hotkey: bool,
    pub is_heavy: bool,
}

impl RegisteredAction {
    pub fn run(&mut self, world: &mut World) {
        match self.system.run((), world) {
            Ok(()) | Err(RunSystemError::Skipped(_)) => {}
            Err(RunSystemError::Failed(error)) => {
                error!("Action failed: {error}");
                world
                    .resource_mut::<ToastsStorage>()
                    .error(error.to_string().trim_end());
            }
        }
    }
}

#[derive(Resource, Deref, Default)]
pub struct ActionRegistry(pub IndexMap<ActionIdentifier, RegisteredAction>);

impl ActionRegistry {
    pub fn run_action(&mut self, world: &mut World, id: impl Into<ActionIdentifier>) {
        let id = id.into();
        if let Some(action) = self.0.get_mut(&id) {
            if action.is_heavy {
                world.write_message(PushTelemetry::new(
                    "phichain.editor.action.invoked",
                    json!({ "action": id }),
                ));
            }

            action.run(world);
        } else {
            error!("Failed to find action with id {}", id);
        }
    }
}

pub struct ActionPlugin;

impl Plugin for ActionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActionRegistry>()
            .add_systems(Update, handle_action_hotkey_system.in_set(GameSet))
            .add_observer(run_action_observer);
    }
}

fn add_action_impl<M1>(
    app: &mut App,
    id: impl Into<ActionIdentifier>,
    system: impl IntoSystem<(), (), M1>,
    hotkey: Option<Hotkey>,
    heavy: bool,
) {
    let id = id.into();

    let action = RegisteredAction {
        system: Box::new({
            let mut sys = IntoSystem::into_system(system);
            sys.initialize(app.world_mut());
            sys
        }),
        enable_hotkey: hotkey.is_some(),
        is_heavy: heavy,
    };

    app.world_mut()
        .resource_mut::<ActionRegistry>()
        .0
        .insert(id.clone(), action);

    if let Some(hotkey) = hotkey {
        app.add_hotkey(id, hotkey);
    }
}

pub trait ActionRegistrationExt {
    fn add_action<M1>(
        &mut self,
        id: impl Into<ActionIdentifier>,
        system: impl IntoSystem<(), (), M1>,
        hotkey: Option<Hotkey>,
    ) -> &mut Self;

    fn add_heavy_action<M1>(
        &mut self,
        id: impl Into<ActionIdentifier>,
        system: impl IntoSystem<(), (), M1>,
        hotkey: Option<Hotkey>,
    ) -> &mut Self;
}

impl ActionRegistrationExt for App {
    fn add_action<M1>(
        &mut self,
        id: impl Into<ActionIdentifier>,
        system: impl IntoSystem<(), (), M1>,
        hotkey: Option<Hotkey>,
    ) -> &mut Self {
        add_action_impl(self, id, system, hotkey, false);
        self
    }

    fn add_heavy_action<M1>(
        &mut self,
        id: impl Into<ActionIdentifier>,
        system: impl IntoSystem<(), (), M1>,
        hotkey: Option<Hotkey>,
    ) -> &mut Self {
        add_action_impl(self, id, system, hotkey, true);
        self
    }
}

fn handle_action_hotkey_system(
    hotkey: HotkeyContext,
    registry: Res<ActionRegistry>,
    mut commands: Commands,
) {
    for (id, _) in registry.0.iter().filter(|(_, action)| action.enable_hotkey) {
        if hotkey.just_pressed(id.clone()) {
            commands.trigger(RunAction(id.clone()));
        }
    }
}

#[derive(Debug, Clone, Event)]
pub struct RunAction(pub Identifier);

fn run_action_observer(event: On<RunAction>, mut commands: Commands) {
    let id = event.event().0.clone();
    commands.queue(move |world: &mut World| {
        world.resource_scope(|world, mut registry: Mut<ActionRegistry>| {
            registry.run_action(world, id);
        });
    });
}
