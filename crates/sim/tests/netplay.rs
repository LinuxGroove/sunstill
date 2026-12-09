//! Two peers play the same course with random inputs over a jittery, reordering
//! link. After the last frame they must agree with each other and with a
//! reference sim that was given every input on time.

use sunstill_sim::world::{Input, MAX_PLAYERS};
use sunstill_sim::{Rollback, Sim};

const COURSE: &str = "\
................................................................................................................
................................................................................................................
................................................................................................................
..........o.o.o...................B?B?B.........o.o..........................B?B...........o.o.o.................
..................m...........................................m...........................................m.....
...............BBBBBB.......................BBBBBBB.......................BBBBBBB................................
................................................................................................................
...........o.o.o.......o..........m........o.o.o.....m..............o.o.o........................................
########################...######################...#######################..##############################....
########################...######################...#######################..##############################....
";

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A player's controls: holds a button for a while, then changes (humans are not white noise).
struct Pad {
    held: Input,
    left: u32,
}
impl Pad {
    fn next(&mut self, r: &mut Rng) -> Input {
        if self.left == 0 {
            self.left = 4 + r.below(40) as u32;
            self.held = Input { left: r.below(5) == 0, right: r.below(5) > 0, jump: r.below(3) == 0, grab: false };
        }
        self.left -= 1;
        let mut i = self.held;
        if r.below(14) == 0 {
            i.jump = false;
            self.held.jump = false;
        }
        i
    }
}

fn course(players: usize) -> Sim {
    let mut s = Sim::from_course(COURSE, 7);
    for i in 0..players {
        s.join(i);
    }
    s
}

/// Every player's input for every frame, and the checksum of a sim that had them all on time.
fn truth(frames: u32, seed: u64, players: usize) -> (u64, Vec<[Input; MAX_PLAYERS]>) {
    let mut sim = course(players);
    let mut r = Rng(seed);
    let mut pads: Vec<Pad> = (0..players).map(|_| Pad { held: Input::default(), left: 0 }).collect();
    let mut all = Vec::new();
    for _ in 0..frames {
        let mut inp = [Input::default(); MAX_PLAYERS];
        for (p, pad) in pads.iter_mut().enumerate() {
            inp[p] = pad.next(&mut r);
        }
        all.push(inp);
        sim.step(&inp);
    }
    (sim.checksum(), all)
}

struct Outcome {
    reference: u64,
    a: u64,
    b: u64,
    rollbacks: u32,
}

fn play(frames: u32, seed: u64, players: usize, max_delay: u64) -> Outcome {
    let (reference, all) = truth(frames, seed, players);
    let (mut a, mut b) = (Rollback::new(course(players)), Rollback::new(course(players)));
    let mut net = Rng(seed ^ 0x9e3779b97f4a7c15);
    // (arrives_at_frame, to_peer, frame, player, input)
    let mut wire: Vec<(u32, usize, u32, usize, Input)> = Vec::new();
    // peer 0 owns players 0 and 2, peer 1 owns players 1 and 3
    for f in 0..frames {
        for p in 0..players {
            let inp = all[f as usize][p];
            let (mine, other) = if p % 2 == 0 { (&mut a, 1) } else { (&mut b, 0) };
            mine.confirm(f, p, inp);
            let delay = net.below(max_delay + 1) as u32;
            wire.push((f + delay, other, f, p, inp));
        }
        // deliver what has arrived, in whatever order the jitter made
        let mut due: Vec<_> = Vec::new();
        let mut rest = Vec::new();
        for w in wire.drain(..) {
            if w.0 <= f { due.push(w) } else { rest.push(w) }
        }
        wire = rest;
        due.sort_by_key(|w| (w.0 ^ (net.next() as u32 & 3), w.2));
        for w in due {
            let peer = if w.1 == 0 { &mut a } else { &mut b };
            assert!(peer.confirm(w.2, w.3, w.4), "an input arrived after the window");
        }
        a.advance();
        b.advance();
    }
    for w in wire.drain(..) {
        let peer = if w.1 == 0 { &mut a } else { &mut b };
        peer.confirm(w.2, w.3, w.4);
    }
    a.settle();
    b.settle();
    assert_eq!(a.frame(), frames);
    Outcome { reference, a: a.sim.checksum(), b: b.sim.checksum(), rollbacks: a.rollbacks + b.rollbacks }
}

#[test]
fn two_peers_match_the_reference_over_a_jittery_link() {
    let mut rollbacks = 0;
    for seed in 1..=20u64 {
        let o = play(3000, seed, 2, 6);
        assert_eq!(o.a, o.b, "seed {seed}: the peers disagree");
        assert_eq!(o.reference, o.a, "seed {seed}: the peers differ from the reference");
        rollbacks += o.rollbacks;
    }
    eprintln!("rollbacks: {rollbacks}");
    assert!(rollbacks > 100, "the test should exercise rollback ({rollbacks})");
}

#[test]
fn four_players_two_per_peer() {
    for seed in 100..=105u64 {
        let o = play(3000, seed, 4, 8);
        assert_eq!(o.a, o.b, "seed {seed}");
        assert_eq!(o.reference, o.a, "seed {seed}");
    }
}

#[test]
fn ten_thousand_frames_with_a_slow_link() {
    for seed in 200..=202u64 {
        let o = play(10_000, seed, 2, 20);
        assert_eq!(o.a, o.b, "seed {seed}");
        assert_eq!(o.reference, o.a, "seed {seed}");
    }
}

#[test]
fn the_sim_is_a_pure_function_of_its_inputs() {
    let a = truth(2000, 5, 2).0;
    assert_eq!(a, truth(2000, 5, 2).0);
    assert_ne!(a, truth(2000, 6, 2).0);
}

#[test]
fn a_player_can_run_and_jump() {
    let mut s = Sim::from_course(COURSE, 1);
    s.join(0);
    let mut inp = [Input::default(); MAX_PLAYERS];
    for _ in 0..40 {
        s.step(&inp);
    }
    assert!(s.players[0].ground, "lands on the ground");
    let x0 = s.players[0].x;
    inp[0].right = true;
    for _ in 0..30 {
        s.step(&inp);
    }
    assert!(s.players[0].x > x0, "runs right");
    let y0 = s.players[0].y;
    inp[0].jump = true;
    s.step(&inp);
    s.step(&inp);
    assert!(s.players[0].y < y0, "jumps");
}

/// The same checksum on every machine and architecture: CI runs this on x86 and ARM.
#[test]
fn golden_checksum() {
    let got = truth(1800, 1, 2).0;
    assert_eq!(got, GOLDEN, "the sim changed (or differs on this machine): {got:#x}");
}
const GOLDEN: u64 = 0x639c45904bb69db0;
