//! The co-op rules: bubbles, rescue, carry and throw, shared lives, lanterns.
use sunstill_sim::fx::Fx;
use sunstill_sim::world::*;

const FLAT: &str = "\
......................................
......................................
......................................
......................................
......................................
......................................
######################################
######################################
";

fn two(course: &str) -> Sim {
    let mut s = Sim::from_course(course, 7);
    s.join(0);
    s.join(1);
    s
}
fn idle() -> [Input; MAX_PLAYERS] {
    [Input::default(); MAX_PLAYERS]
}
fn run(s: &mut Sim, n: usize, f: impl Fn(usize) -> [Input; MAX_PLAYERS]) {
    for k in 0..n {
        s.step(&f(k));
    }
}

#[test]
fn thorns_make_a_bubble_and_a_touch_rescues() {
    let mut s = two(FLAT);
    run(&mut s, 60, |_| idle());
    s.players[0].state = BUBBLE;
    s.players[0].timer = 0;
    // partner 1 stands beside; bubble drifts into it
    s.players[1].x = s.players[0].x;
    s.players[1].y = s.players[0].y;
    s.step(&idle());
    assert_eq!(s.players[0].state, ALIVE);
    assert!(s.players[0].inv > 0);
    assert_eq!(s.lives, START_LIVES);
}

#[test]
fn a_bubble_that_times_out_costs_one_shared_life() {
    let mut s = two(FLAT);
    run(&mut s, 60, |_| idle());
    s.players[0].state = BUBBLE;
    s.players[0].timer = 0;
    s.players[0].y = Fx::px(16);
    s.players[1].x = Fx::px(500);
    run(&mut s, 481, |_| idle());
    assert_eq!(s.players[0].state, ALIVE);
    assert_eq!(s.lives, START_LIVES - 1);
}

#[test]
fn running_out_of_lives_fails_the_course() {
    let mut s = two(FLAT);
    s.lives = 0;
    s.players[0].state = BUBBLE;
    s.players[0].y = Fx::px(16);
    s.players[1].x = Fx::px(500);
    run(&mut s, 481, |_| idle());
    assert!(s.failed);
}

#[test]
fn grab_carries_and_grab_throws() {
    let mut s = two(FLAT);
    run(&mut s, 60, |_| idle());
    let mut g = idle();
    g[0].grab = true;
    s.step(&g);
    assert_eq!(s.players[1].state, CARRIED);
    assert_eq!(s.players[0].carrying, 1);
    run(&mut s, 5, |_| idle());
    let y0 = s.players[1].y;
    assert!(y0 < s.players[0].y);
    // press again: throw
    s.step(&g);
    assert_eq!(s.players[1].state, ALIVE);
    run(&mut s, 10, |_| idle());
    assert!(s.players[1].x != s.players[0].x);
}

#[test]
fn the_carried_can_wriggle_free() {
    let mut s = two(FLAT);
    run(&mut s, 60, |_| idle());
    let mut g = idle();
    g[0].grab = true;
    s.step(&g);
    let mut j = idle();
    j[1].jump = true;
    s.step(&j);
    assert_eq!(s.players[1].state, ALIVE);
    assert_eq!(s.players[0].carrying, -1);
}

#[test]
fn a_lantern_sets_the_checkpoint_and_the_arch_clears() {
    let course = "\
..........
..........
..........
..........
..........
..........
..L.....G.
##########
##########
";
    let mut s = two(course);
    run(&mut s, 120, |_| idle());
    assert_ne!(s.checkpoint, (2 * TILE, 2 * TILE));
    assert!(!s.cleared);
    run(&mut s, 200, |_| {
        let mut i = idle();
        i[0].right = true;
        i
    });
    assert!(s.cleared);
}

#[test]
fn save_and_load_keep_the_new_state() {
    let mut s = two(FLAT);
    run(&mut s, 60, |_| idle());
    s.players[0].state = BUBBLE;
    s.players[0].timer = 33;
    s.lives = 3;
    s.step(&idle());
    let bytes = s.save();
    let sum = s.checksum();
    let mut t = two(FLAT);
    assert!(t.load(&bytes));
    assert_eq!(t.checksum(), sum);
    assert_eq!(t.lives, 3);
}

#[test]
fn a_head_hit_opens_a_gift_block_and_breaks_a_brick() {
    let course = "\
..........
..........
..........
..........
..........
..?.B.....
..........
..........
##########
##########
";
    let mut s = two(course);
    // stand under the gift block (col 2) and jump
    s.players[0].x = Fx::px(2 * TILE + 2);
    s.players[0].y = Fx::px(8 * TILE - 28);
    run(&mut s, 20, |_| idle());
    run(&mut s, 30, |k| {
        let mut i = idle();
        i[0].jump = k < 20;
        i
    });
    assert_eq!(s.tiles[5 * 10 + 2], b'X');
    assert_eq!(s.players[0].coins, 1);
    s.players[0].x = Fx::px(4 * TILE + 2);
    s.players[0].y = Fx::px(8 * TILE - 28);
    run(&mut s, 20, |_| idle());
    run(&mut s, 30, |k| {
        let mut i = idle();
        i[0].jump = k < 20;
        i
    });
    assert_eq!(s.tiles[5 * 10 + 4], b'.');
}

#[test]
fn a_gloomling_bites_a_stomp_ends_it_and_a_lantern_fades_it() {
    // bites: stand in its way
    let mut s = two("..........\n..........\n..........\n..........\n..........\n..........\n..........\n....g.....\n##########\n##########\n");
    s.players[0].x = Fx::px(4 * TILE);
    s.players[0].y = Fx::px(8 * TILE - 28);
    s.players[1].x = Fx::px(9 * TILE);
    run(&mut s, 5, |_| idle());
    assert_eq!(s.players[0].state, BUBBLE);

    // stomp: drop onto it
    let mut s = two("..........\n..........\n..........\n..........\n..........\n..........\n..........\n....g.....\n##########\n##########\n");
    s.walkers[0].vx = Fx::ZERO;
    s.walkers[0].pause = 200;
    s.players[0].x = Fx::px(4 * TILE + 1);
    s.players[0].y = Fx::px(8 * TILE - 28 - 30);
    s.players[1].x = Fx::px(9 * TILE);
    run(&mut s, 40, |_| idle());
    assert!(!s.walkers[0].alive);
    assert_eq!(s.players[0].state, ALIVE);

    // light: a lantern near by
    let mut s = two("..........\n..........\n..........\n..........\n..........\n..........\n..........\n..L.g.....\n##########\n##########\n");
    s.players[1].x = Fx::px(9 * TILE);
    run(&mut s, 2, |_| idle());
    assert!(!s.walkers[0].alive);
}

/// The shipped course loads, is wide enough and has everything it promises.
#[test]
fn green_one_is_a_real_course() {
    let course = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../game/courses/green1.txt")).unwrap();
    let s = Sim::from_course(&course, 1);
    assert!(s.cols >= 160);
    assert!(s.tiles.contains(&b'G') && s.tiles.contains(&b'L') && s.tiles.contains(&b'T'));
    assert!(s.walkers.iter().any(|w| w.kind == 1) && s.walkers.iter().any(|w| w.kind == 0));
    assert!(s.coins.len() >= 10);
}

/// A simple bot: run right, jump at gaps, walls and anything in the way.
fn bot(s: &Sim, i: usize) -> Input {
    let p = &s.players[i];
    let (x, y) = (p.x.floor(), p.y.floor());
    let ahead = (x + 12 + 10).div_euclid(TILE);
    let feet = (y + 28).div_euclid(TILE);
    let tile = |c: i32, r: i32| {
        if c < 0 || c >= s.cols || r < 0 || r >= s.rows { b'.' } else { s.tiles[(r * s.cols + c) as usize] }
    };
    let solid = |c: i32, r: i32| matches!(tile(c, r), b'#' | b'B' | b'?' | b'X');
    let gap = !solid(ahead, feet) && !solid(ahead + 1, feet);
    let wall = solid(ahead, feet - 1);
    let hazard = tile(ahead, feet - 1) == b'T' || tile(ahead + 1, feet - 1) == b'T';
    let critter = s.walkers.iter().any(|w| w.alive && (w.x.floor() - x).abs() < 40 && (w.x.floor() - x) > 0);
    Input { right: true, jump: (p.ground && (gap || wall || hazard || critter)) || (!p.ground && p.vy.0 < 0), ..Default::default() }
}

#[test]
fn a_bot_can_finish_green_one() {
    let course = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../game/courses/green1.txt")).unwrap();
    let mut s = two(&course);
    for _ in 0..6000 {
        let mut i = idle();
        i[0] = bot(&s, 0);
        i[1] = bot(&s, 1);
        s.step(&i);
        if s.cleared || s.failed {
            break;
        }
    }
    println!("bot: cleared={} failed={} lives={} x0={} x1={}", s.cleared, s.failed, s.lives, s.players[0].x.floor(), s.players[1].x.floor());
    assert!(s.cleared, "the bots got to x={} / {} with {} lives", s.players[0].x.floor() / 16, s.players[1].x.floor() / 16, s.lives);
}
