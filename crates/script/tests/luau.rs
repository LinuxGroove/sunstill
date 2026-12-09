//! The Luau Mossback must play exactly like the native one, through the same
//! two-peer rollback test, and the sandbox must keep nondeterminism out.

use std::sync::Arc;
use sunstill_script::Script;
use sunstill_sim::world::{Input, MAX_PLAYERS};
use sunstill_sim::{Decision, Rollback, Sim};

const COURSE: &str = "\
................................................................................................................
................................................................................................................
..................m...........................................m...........................................m.....
...............BBBBBB.......................BBBBBBB.......................BBBBBBB................................
...........o.o.o.......o..........m........o.o.o.....m..............o.o.o........................................
########################...######################...#######################..##############################....
########################...######################...#######################..##############################....
";
const MOSSBACK: &str = include_str!("../scripts/mossback.luau");

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn sim(luau: bool) -> Sim {
    let mut s = Sim::from_course(COURSE, 7);
    s.join(0);
    s.join(1);
    if luau {
        s = s.with_behavior(Arc::new(Script::load(MOSSBACK).expect("the Mossback loads")));
    }
    s
}

fn inputs(frames: u32, seed: u64) -> Vec<[Input; MAX_PLAYERS]> {
    let mut r = Rng(seed);
    let mut held = [Input::default(); 2];
    (0..frames)
        .map(|f| {
            let mut out = [Input::default(); MAX_PLAYERS];
            for p in 0..2 {
                if f % 17 == p as u32 * 5 {
                    held[p] = Input { left: r.next() % 5 == 0, right: r.next() % 5 > 0, jump: r.next() % 3 == 0, grab: false };
                }
                out[p] = held[p];
            }
            out
        })
        .collect()
}

#[test]
fn the_luau_mossback_plays_like_the_native_one() {
    for seed in 1..=10 {
        let all = inputs(3000, seed);
        let (mut a, mut b) = (sim(false), sim(true));
        for inp in &all {
            a.step(inp);
            b.step(inp);
            assert_eq!(a.checksum(), b.checksum(), "seed {seed} frame {}", a.frame);
        }
    }
}

#[test]
fn luau_peers_agree_through_rollback() {
    for seed in 1..=10u64 {
        let all = inputs(3000, seed);
        let mut reference = sim(false);
        for inp in &all {
            reference.step(inp);
        }
        let (mut a, mut b) = (Rollback::new(sim(true)), Rollback::new(sim(true)));
        let mut net = Rng(seed ^ 0xabcdef);
        let mut wire: Vec<(u32, usize, u32, usize, Input)> = Vec::new();
        for f in 0..3000u32 {
            for p in 0..2 {
                let inp = all[f as usize][p];
                let (mine, other) = if p == 0 { (&mut a, 1) } else { (&mut b, 0) };
                mine.confirm(f, p, inp);
                wire.push((f + (net.next() % 7) as u32, other, f, p, inp));
            }
            let mut rest = Vec::new();
            for w in wire.drain(..) {
                if w.0 <= f {
                    let peer = if w.1 == 0 { &mut a } else { &mut b };
                    assert!(peer.confirm(w.2, w.3, w.4));
                } else {
                    rest.push(w);
                }
            }
            wire = rest;
            a.advance();
            b.advance();
        }
        for w in wire.drain(..) {
            let peer = if w.1 == 0 { &mut a } else { &mut b };
            peer.confirm(w.2, w.3, w.4);
        }
        a.settle();
        b.settle();
        assert_eq!(a.sim.checksum(), b.sim.checksum(), "seed {seed}: peers differ");
        assert_eq!(a.sim.checksum(), reference.checksum(), "seed {seed}: differs from the native reference");
        assert!(a.rollbacks + b.rollbacks > 0);
    }
}

fn d() -> Decision {
    Decision { vx: 100, pause: 0, hit_wall: false, at_edge: false, roll: 1 }
}

#[test]
fn the_sandbox_has_no_clock_no_random_no_libm_and_no_hash_order() {
    let s = Script::load("function decide(vx, pause, w, e, r) return vx, pause end").unwrap();
    for name in ["os", "io", "pairs", "next", "pcall", "print", "tostring", "debug", "coroutine", "loadstring", "require"] {
        assert!(!s.globals_exist(name), "{name} should not be there");
    }
    for bad in ["return math.sin(1)", "return math.random()", "return os.clock()", "return math.sqrt(2)", "return math.pow(2, 3)"] {
        let src = format!("function decide(vx, pause, w, e, r) local x = (function() {bad} end)() return vx, pause end");
        let sc = Script::load(&src).unwrap();
        assert!(sc.try_decide(d()).is_err(), "{bad} should fail");
    }
}

#[test]
fn a_runaway_script_is_stopped_by_a_step_count() {
    let s = Script::load("function decide(vx, pause, w, e, r) while true do end return vx, pause end").unwrap();
    assert!(s.try_decide(d()).is_err());
    // and the sim just keeps the creature as it was, the same on every machine
    use sunstill_sim::Behavior;
    assert_eq!(s.decide(d()), (100, 0));
}

#[test]
fn a_script_must_return_whole_numbers() {
    let s = Script::load("function decide(vx, pause, w, e, r) return vx / 3, pause end").unwrap();
    assert!(s.try_decide(Decision { vx: 100, ..d() }).is_err());
}
