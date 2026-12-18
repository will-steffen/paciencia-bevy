#[cfg(target_os = "android")]
extern crate self as paciencia;
mod board;
#[cfg(target_os = "android")]
pub mod game;

use bevy::prelude::*;
use bevy::window::WindowResizeConstraints;
use paciencia::game::Game;
use rand::rngs::SmallRng;

#[cfg_attr(target_os = "android", bevy_main)]
fn main() {
    let mut rng: SmallRng = rand::make_rng();
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Paciência".into(),
                resolution: (1080, 760).into(),
                resize_constraints: WindowResizeConstraints {
                    min_width: 320.0,
                    min_height: 420.0,
                    ..default()
                },
                ..default()
            }),
            ..default()
        }))
        .insert_resource(Game::deal(&mut rng))
        .add_plugins(board::BoardPlugin)
        .run();
}
