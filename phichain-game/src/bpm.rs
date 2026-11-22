//! BPM points are entities, and [`BpmIndex`] caches them for converting between beats and seconds.

use bevy::prelude::*;
use phichain_chart::bpm_list::{BpmList, BpmPoint};
use phichain_chart::id::BpmPointId;

/// Every [`BpmPoint`] in beat order, rebuilt whenever one changes.
///
/// It exists while there is at least one point, which is while a chart is loaded.
#[derive(Resource, Debug, Deref)]
pub struct BpmIndex(BpmList);

pub struct BpmPlugin;

impl Plugin for BpmPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(|_: On<Insert<BpmPoint>>, mut commands: Commands| {
            commands.queue(rebuild);
        })
        .add_observer(|_: On<Remove<BpmPoint>>, mut commands: Commands| {
            commands.queue(rebuild);
        });
    }
}

fn rebuild(world: &mut World) {
    let mut points: Vec<_> = world
        .query::<(&BpmPointId, &BpmPoint)>()
        .iter(world)
        .map(|(id, point)| (*id, *point))
        .collect();
    if points.is_empty() {
        world.remove_resource::<BpmIndex>();
        return;
    }
    points.sort_by_key(|(id, point)| (point.beat, *id));
    let points = points.into_iter().map(|(_, point)| point).collect();
    world.insert_resource(BpmIndex(BpmList::new(points)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use phichain_chart::beat;

    #[test]
    fn index_follows_points_and_goes_away_with_the_last_one() {
        let mut app = App::new();
        app.add_plugins(BpmPlugin);
        let world = app.world_mut();
        let first = world.spawn(BpmPoint::new(beat!(0), 120.0)).id();
        let second = world.spawn(BpmPoint::new(beat!(4), 240.0)).id();
        world.flush();
        assert_eq!(world.resource::<BpmIndex>().time_at(beat!(8)), 3.0);

        world.despawn(second);
        world.flush();
        assert_eq!(world.resource::<BpmIndex>().time_at(beat!(8)), 4.0);

        world.despawn(first);
        world.flush();
        assert!(!world.contains_resource::<BpmIndex>());
    }
}
