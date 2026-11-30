use bevy::ecs::system::{RegisteredSystemError, SystemId, SystemInput};
use bevy::prelude::*;

/// Run systems that draw a part of the ui
pub trait RunUiExt {
    /// Like [`World::run_system_with`], but a system skipped for its parameters draws nothing, which is not an error
    fn run_ui<I: SystemInput + 'static>(&mut self, id: SystemId<I>, input: I::Inner<'_>) -> Result;

    /// Like [`World::run_system_cached_with`], but a system skipped for its parameters draws nothing, which is not an error
    fn run_ui_cached<I: SystemInput + 'static, M>(
        &mut self,
        system: impl IntoSystem<I, (), M> + 'static,
        input: I::Inner<'_>,
    ) -> Result;
}

impl RunUiExt for World {
    fn run_ui<I: SystemInput + 'static>(&mut self, id: SystemId<I>, input: I::Inner<'_>) -> Result {
        skipped_as_drawn(self.run_system_with(id, input))
    }

    fn run_ui_cached<I: SystemInput + 'static, M>(
        &mut self,
        system: impl IntoSystem<I, (), M> + 'static,
        input: I::Inner<'_>,
    ) -> Result {
        skipped_as_drawn(self.run_system_cached_with(system, input))
    }
}

fn skipped_as_drawn<I: SystemInput + 'static>(
    result: Result<(), RegisteredSystemError<I>>,
) -> Result {
    match result {
        Ok(()) | Err(RegisteredSystemError::Skipped(_)) => Ok(()),
        Err(RegisteredSystemError::Failed(error)) => Err(error),
        Err(error) => Err(error.into()),
    }
}
