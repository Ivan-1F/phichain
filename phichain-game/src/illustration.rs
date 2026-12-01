use crate::{
    constants::{ILLUSTRATION_ALPHA, ILLUSTRATION_BLUR},
    GameSet,
};
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use image::{DynamicImage, ImageResult};
use std::path::PathBuf;

use super::GameViewport;

pub struct IllustrationPlugin;

impl Plugin for IllustrationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                resize_illustration_system,
                place_everything_above_illustration_system,
            )
                .in_set(GameSet)
                .run_if(any_with_component::<Illustration>),
        );
    }
}

#[derive(Resource)]
pub struct IllustrationAssetId(pub AssetId<Image>);

#[derive(Component)]
pub struct Illustration;

pub fn open_illustration(path: PathBuf) -> ImageResult<DynamicImage> {
    let image = image::open(path)?;

    // The illustration is only shown as a heavily blurred background,
    // so downscale it first and blur with a proportionally smaller sigma
    const MAX_DIMENSION: u32 = 1024;
    let largest = image.width().max(image.height());
    let (image, sigma) = if largest > MAX_DIMENSION {
        let scale = MAX_DIMENSION as f32 / largest as f32;
        (
            image.thumbnail(MAX_DIMENSION, MAX_DIMENSION),
            ILLUSTRATION_BLUR * scale,
        )
    } else {
        (image, ILLUSTRATION_BLUR)
    };

    Ok(image.fast_blur(sigma))
}

pub fn load_illustration(image: DynamicImage, commands: &mut Commands) {
    let is_srgb = matches!(
        image.color(),
        image::ColorType::Rgb8 | image::ColorType::Rgba8
    );

    commands.queue(move |world: &mut World| {
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            if world.query::<&Illustration>().single(world).is_ok() {
                warn!("Trying to spawn illustration with Illustration exists");
                return;
            }
            let handle = images.add(Image::from_dynamic(
                image,
                is_srgb,
                RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
            ));
            world.insert_resource(IllustrationAssetId(handle.id()));
            world.spawn((
                Sprite {
                    color: Color::WHITE.with_alpha(ILLUSTRATION_ALPHA),
                    ..Sprite::from_image(handle)
                },
                Illustration,
            ));
        });
    });
}

pub fn unload_illustration(world: &mut World) {
    let entities: Vec<_> = world
        .query_filtered::<Entity, With<Illustration>>()
        .iter(world)
        .collect();
    for entity in entities {
        world.despawn(entity);
    }
    if let Some(IllustrationAssetId(id)) = world.remove_resource::<IllustrationAssetId>() {
        world.resource_mut::<Assets<Image>>().remove(id);
    }
}

fn resize_illustration_system(
    mut query: Query<&mut Sprite, With<Illustration>>,
    viewport: Res<GameViewport>,
) -> Result {
    let mut illustration = query.single_mut()?;
    let size = Some(viewport.0.size());
    if illustration.custom_size != size {
        illustration.custom_size = size;
    }

    Ok(())
}

fn place_everything_above_illustration_system(
    mut query: Query<&mut Transform, Without<Illustration>>,
) {
    for mut transform in &mut query {
        transform.translation.z = 1.0;
    }
}
