//! Sunstill, first window: the sim drawn side on, two players on one keyboard.
//! P1: A/D move, W jump, S grab. P2: arrows, Right Shift jump, Right Ctrl grab.
use bevy::prelude::*;
use potluck::creatures::{people, PartMaterials, Person};
use potluck::skins::LOOKS;
use sunstill_sim::world::*;

const COURSE: &str = include_str!("../courses/green1.txt");

#[derive(Resource)]
struct Game(Sim);

#[derive(Component)]
struct Avatar(usize);

fn main() {
    let mut sim = Sim::from_course(COURSE, 1);
    sim.join(0);
    sim.join(1);
    App::new()
        .add_plugins(DefaultPlugins)
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(Game(sim))
        .add_systems(Startup, setup)
        .add_systems(FixedUpdate, step)
        .init_resource::<PartMaterials>()
        .add_systems(Update, (draw, people.after(draw)))
        .run();
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, game: Res<Game>) {
    commands.spawn((Camera3d::default(), Projection::from(OrthographicProjection { scale: 0.028, ..OrthographicProjection::default_3d() }), Transform::from_xyz(0.0, 0.0, 100.0)));
    commands.spawn((DirectionalLight { illuminance: 8000.0, ..default() }, Transform::from_xyz(-20.0, 40.0, 60.0).looking_at(Vec3::ZERO, Vec3::Y)));
    let tile = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let ground = mats.add(Color::srgb(0.35, 0.55, 0.3));
    let brick = mats.add(Color::srgb(0.7, 0.4, 0.25));
    let gift = mats.add(Color::srgb(0.9, 0.75, 0.2));
    let thorn = mats.add(Color::srgb(0.6, 0.1, 0.3));
    let lamp = mats.add(Color::srgb(1.0, 0.8, 0.4));
    for r in 0..game.0.rows {
        for c in 0..game.0.cols {
            let m = match game.0.tiles[(r * game.0.cols + c) as usize] {
                b'#' => &ground, b'B' => &brick, b'?' => &gift, b'T' => &thorn, b'L' | b'G' => &lamp,
                _ => continue,
            };
            commands.spawn((Mesh3d(tile.clone()), MeshMaterial3d(m.clone()), Transform::from_xyz(c as f32 + 0.5, -(r as f32) - 0.5, 0.0)));
        }
    }
    for (i, look) in [&LOOKS[0], &LOOKS[3]].into_iter().enumerate() {
        commands.spawn((Person::new(look), Transform::default(), Visibility::default(), Avatar(i)));
    }
}

fn step(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<Game>) {
    let mut inputs = [Input::default(); MAX_PLAYERS];
    inputs[0] = Input { left: keys.pressed(KeyCode::KeyA), right: keys.pressed(KeyCode::KeyD), jump: keys.pressed(KeyCode::KeyW), grab: keys.pressed(KeyCode::KeyS) };
    inputs[1] = Input { left: keys.pressed(KeyCode::ArrowLeft), right: keys.pressed(KeyCode::ArrowRight), jump: keys.pressed(KeyCode::ShiftRight), grab: keys.pressed(KeyCode::ControlRight) };
    game.0.step(&inputs);
}

fn draw(game: Res<Game>, mut q: Query<(&Avatar, &mut Transform, &mut Visibility)>, mut cam: Query<&mut Transform, (With<Camera3d>, Without<Avatar>)>) {
    let mut mid = 0.0;
    for (a, mut t, mut v) in &mut q {
        let p = &game.0.players[a.0];
        let (x, y) = (p.x.floor() as f32 / TILE as f32 + 0.375, -((p.y.floor() + 28) as f32) / TILE as f32);
        t.translation = Vec3::new(x, y, 0.0);
        t.rotation = Quat::from_rotation_y(-(p.face as f32) * std::f32::consts::FRAC_PI_2);
        t.scale = if p.state == BUBBLE { Vec3::splat(1.5) } else { Vec3::ONE };
        *v = if p.joined { Visibility::Visible } else { Visibility::Hidden };
        mid += x / 2.0;
    }
    if let Ok(mut c) = cam.single_mut() {
        c.translation.x += (mid - c.translation.x) * 0.1;
        c.translation.y = -game.0.rows as f32 + 6.0;
    }
}
