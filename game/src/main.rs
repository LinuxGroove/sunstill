//! Sunstill, first window: the sim drawn side on, two players on one keyboard.
//! P1: A/D move, W jump, S grab. P2: arrows, Right Shift jump, Right Ctrl grab.
//! Online: `cargo run -- host` prints a key and address; the friend runs
//! `cargo run -- join KEY ADDR`. Each plays with the P1 keys.
use bevy::prelude::*;
use potluck::creatures::{people, PartMaterials, Person};
use potluck::skins::LOOKS;
use std::sync::Mutex;
use sunstill_link::{iroh_link::IrohLink, Session};
use sunstill_sim::net::Peer;
use sunstill_sim::world::*;

const COURSE: &str = include_str!("../courses/green1.txt");

#[derive(Resource)]
struct Game {
    /// What is drawn: the local sim, or a copy of the online one.
    view: Sim,
    local: bool,
    online: Option<Mutex<Session<IrohLink>>>,
    fresh: Sim,
}

/// A tile that can change (bricks and gift blocks), by its index in the course.
#[derive(Component)]
struct Tile(usize, Handle<Mesh>);

#[derive(Resource)]
struct UsedLook(Handle<Mesh>);

#[derive(Component)]
struct Avatar(usize);

#[derive(Component)]
struct Hud;

#[derive(Component)]
struct Critter(usize);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut sim = Sim::from_course(COURSE, 1);
    sim.join(0);
    sim.join(1);
    let online = match args.first().map(|s| s.as_str()) {
        Some("host") => {
            let link = IrohLink::host().expect("couldn't start hosting");
            println!("Tell your friend to run:\n  cargo run -- join {} {}\n(other addresses to try: {})", link.key, link.addrs.first().cloned().unwrap_or_default(), link.addrs.join(" "));
            Some(Session::new(Peer::new(sim.clone(), true, vec![0]), link))
        }
        Some("join") if args.len() >= 3 => {
            let link = IrohLink::join(&args[1], &args[2]).expect("couldn't join");
            Some(Session::new(Peer::new(sim.clone(), false, vec![1]), link))
        }
        _ => None,
    };
    App::new()
        .add_plugins(DefaultPlugins)
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(Game { fresh: sim.clone(), view: sim, local: online.is_none(), online: online.map(Mutex::new) })
        .add_systems(Startup, setup)
        .add_systems(FixedUpdate, step)
        .init_resource::<PartMaterials>()
        .add_systems(Update, (draw, hud, critters, tiles, restart, people.after(draw)))
        .run();
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>, game: Res<Game>) {
    commands.spawn((Camera3d::default(), Projection::from(OrthographicProjection { scale: 0.028, ..OrthographicProjection::default_3d() }), Transform::from_xyz(0.0, 0.0, 100.0)));
    commands.spawn((DirectionalLight { illuminance: 8000.0, ..default() }, Transform::from_xyz(-20.0, 40.0, 60.0).looking_at(Vec3::ZERO, Vec3::Y)));
    // Potluck's own block pictures, drawn side-on
    let atlas = potluck::textures::build(&mut images);
    let art = mats.add(StandardMaterial { base_color_texture: Some(atlas.color.clone()), unlit: true, perceptual_roughness: 1.0, ..default() });
    let mut quad = |name: &str| -> Handle<Mesh> {
        let [u0, v0, u1, v1] = potluck::textures::BlockAtlas::uv(atlas.tile(name));
        let mut m: Mesh = Rectangle::new(1.0, 1.0).into();
        if let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) = m.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
            for p in uv.iter_mut() {
                *p = [u0 + p[0] * (u1 - u0), v0 + p[1] * (v1 - v0)];
            }
        }
        meshes.add(m)
    };
    let (m_top, m_dirt, m_brick, m_gift, m_used, m_lamp, m_thorn) = (quad("grass_side"), quad("dirt"), quad("mossy_brick"), quad("hay_side"), quad("cobble"), quad("lantern"), quad("bush"));
        for r in 0..game.view.rows {
        for c in 0..game.view.cols {
            let at = |c: i32, r: i32| if c < 0 || r < 0 || c >= game.view.cols || r >= game.view.rows { b'.' } else { game.view.tiles[(r * game.view.cols + c) as usize] };
            let me = at(c, r);
            let mesh = match me {
                b'#' => if at(c, r - 1) == b'#' { &m_dirt } else { &m_top },
                b'B' => &m_brick, b'?' => &m_gift, b'X' => &m_used, b'T' => &m_thorn, b'L' | b'G' => &m_lamp,
                _ => continue,
            };
            let mut e = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(art.clone()), Transform::from_xyz(c as f32 + 0.5, -(r as f32) - 0.5, 0.0)));
            if matches!(me, b'B' | b'?') {
                e.insert(Tile((r * game.view.cols + c) as usize, mesh.clone()));
            }
        }
    }
    // earth below the course, so the hills end at the ground
    let deep = mats.add(StandardMaterial { base_color: Color::srgb(0.28, 0.2, 0.14), unlit: true, ..default() });
    commands.spawn((Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))), MeshMaterial3d(deep), Transform::from_xyz(game.view.cols as f32 / 2.0, -16.0 - 20.0, -1.0).with_scale(Vec3::new(game.view.cols as f32 + 80.0, 40.0, 1.0))));
    // a sky, and hills far behind
    commands.insert_resource(ClearColor(Color::srgb(0.55, 0.78, 0.95)));
    let hill = meshes.add(Sphere::new(0.5).mesh().uv(32, 16));
    for (k, (shade, depth, h)) in [(0.45, -8.0, 7.0), (0.35, -5.0, 4.5)].into_iter().enumerate() {
        let m = mats.add(StandardMaterial { base_color: Color::srgb(0.35 + 0.1 * k as f32, shade + 0.25, 0.4), unlit: true, ..default() });
        for i in 0..game.view.cols / 14 + 2 {
            let w = 10.0 + ((i * 7 + k as i32 * 3) % 5) as f32 * 2.0;
            commands.spawn((Mesh3d(hill.clone()), MeshMaterial3d(m.clone()), Transform::from_xyz(i as f32 * 14.0 + k as f32 * 6.0, -13.0 - ((i % 3) as f32) * 0.5, depth).with_scale(Vec3::new(w * 1.6, h * 2.0, 1.0))));
        }
    }
    commands.insert_resource(UsedLook(m_used.clone()));
    let blob = meshes.add(Cuboid::new(14.0 / 16.0, 12.0 / 16.0, 0.8));
    let friend = mats.add(Color::srgb(0.3, 0.55, 0.3));
    let gloom = mats.add(StandardMaterial { base_color: Color::srgb(0.08, 0.05, 0.12), emissive: Color::srgb(0.25, 0.2, 0.05).into(), ..default() });
    for (k, w) in game.view.walkers.iter().enumerate() {
        let m = if w.kind == 1 { gloom.clone() } else { friend.clone() };
        commands.spawn((Mesh3d(blob.clone()), MeshMaterial3d(m), Transform::default(), Visibility::default(), Critter(k)));
    }
    commands.spawn((Text::new(""), Node { position_type: PositionType::Absolute, left: Val::Px(16.0), top: Val::Px(12.0), ..default() }, Hud));
    for (i, look) in [&LOOKS[0], &LOOKS[3]].into_iter().enumerate() {
        commands.spawn((Person::new(look), Transform::default(), Visibility::default(), Avatar(i)));
    }
}

fn step(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<Game>) {
    let p1 = Input { left: keys.pressed(KeyCode::KeyA), right: keys.pressed(KeyCode::KeyD), jump: keys.pressed(KeyCode::KeyW), grab: keys.pressed(KeyCode::KeyS) };
    if let Some(net) = &game.online {
        let mut s = net.lock().unwrap();
        s.frame(&[p1]);
        let sim = s.peer.rb.sim.clone();
        drop(s);
        game.view = sim;
        return;
    }
    let mut inputs = [Input::default(); MAX_PLAYERS];
    inputs[0] = p1;
    inputs[1] = Input { left: keys.pressed(KeyCode::ArrowLeft), right: keys.pressed(KeyCode::ArrowRight), jump: keys.pressed(KeyCode::ShiftRight), grab: keys.pressed(KeyCode::ControlRight) };
    game.view.step(&inputs);
}

fn draw(game: Res<Game>, mut q: Query<(&Avatar, &mut Transform, &mut Visibility)>, mut cam: Query<&mut Transform, (With<Camera3d>, Without<Avatar>)>) {
    let mut mid = 0.0;
    for (a, mut t, mut v) in &mut q {
        let p = &game.view.players[a.0];
        let (x, y) = (p.x.floor() as f32 / TILE as f32 + 0.375, -((p.y.floor() + 28) as f32) / TILE as f32);
        t.translation = Vec3::new(x, y, 0.0);
        t.rotation = Quat::from_rotation_y(-(p.face as f32) * std::f32::consts::FRAC_PI_2);
        t.scale = if p.state == BUBBLE { Vec3::splat(1.5) } else { Vec3::ONE };
        *v = if p.joined { Visibility::Visible } else { Visibility::Hidden };
        mid += x / 2.0;
    }
    if let Ok(mut c) = cam.single_mut() {
        let half = 18.0;
        let want = mid.clamp(half, (game.view.cols as f32 - half).max(half));
        c.translation.x += (want - c.translation.x) * 0.1;
        c.translation.y = -game.view.rows as f32 + 6.0;
    }
}

fn hud(game: Res<Game>, mut q: Query<&mut Text, With<Hud>>) {
    let Ok(mut t) = q.single_mut() else { return };
    let s = &game.view;
    let mut line = format!("Lives {}   ", s.lives.max(0));
    for (i, p) in s.players.iter().enumerate().filter(|(_, p)| p.joined) {
        line += &format!("P{} coins {}{}   ", i + 1, p.coins, if p.state == BUBBLE { " (bubble!)" } else { "" });
    }
    if s.cleared {
        line += "Course clear! (R to play again)";
    } else if s.failed {
        line += "Out of lives (R to try again)";
    }
    **t = line;
}

fn critters(game: Res<Game>, mut q: Query<(&Critter, &mut Transform, &mut Visibility)>) {
    for (c, mut t, mut v) in &mut q {
        let Some(w) = game.view.walkers.get(c.0) else { continue };
        *v = if w.alive { Visibility::Visible } else { Visibility::Hidden };
        t.translation = Vec3::new(w.x.floor() as f32 / TILE as f32 + 0.44, -(w.y.floor() as f32 + 6.0) / TILE as f32, 0.0);
    }
}

fn tiles(game: Res<Game>, used: Res<UsedLook>, mut q: Query<(&Tile, &mut Visibility, &mut Mesh3d)>) {
    for (t, mut v, mut m) in &mut q {
        match game.view.tiles[t.0] {
            b'.' => *v = Visibility::Hidden,
            b'X' => {
                *v = Visibility::Visible;
                m.0 = used.0.clone();
            }
            _ => {
                *v = Visibility::Visible;
                m.0 = t.1.clone();
            }
        }
    }
}

/// R starts the course again (alone at the keyboard; online, the host would
/// have to agree, which comes later).
fn restart(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<Game>) {
    if game.online.is_none() && keys.just_pressed(KeyCode::KeyR) {
        game.view = game.fresh.clone();
    }
}
