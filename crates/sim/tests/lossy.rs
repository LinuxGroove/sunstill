//! The netcode over a link that drops, duplicates, delays and reorders packets, and
//! what happens when a peer's state is corrupted.

use sunstill_sim::net::{Packet, Peer};
use sunstill_sim::world::{Input, MAX_PLAYERS};
use sunstill_sim::Sim;

const COURSE: &str = "\
................................................................................................................
................................................................................................................
..................m...........................................m...........................................m.....
...............BBBBBB.......................BBBBBBB.......................BBBBBBB................................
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

fn sim() -> Sim {
    let mut s = Sim::from_course(COURSE, 7);
    for i in 0..4 {
        s.join(i);
    }
    s
}

fn script(frames: u32, seed: u64) -> Vec<[Input; MAX_PLAYERS]> {
    let mut r = Rng(seed);
    let mut held = [Input::default(); MAX_PLAYERS];
    (0..frames)
        .map(|f| {
            let mut out = [Input::default(); MAX_PLAYERS];
            for p in 0..MAX_PLAYERS {
                if f % 19 == p as u32 * 4 {
                    held[p] = Input { left: r.below(5) == 0, right: r.below(5) > 0, jump: r.below(3) == 0, grab: false };
                }
                out[p] = held[p];
            }
            out
        })
        .collect()
}

struct Link {
    loss: u64,    // percent
    dup: u64,     // percent
    delay: u64,   // 0..=delay ticks
    pipe: Vec<(u64, usize, Vec<u8>)>,
    now: u64,
    sent: u64,
}
impl Link {
    fn send(&mut self, to: usize, bytes: Vec<u8>, r: &mut Rng) {
        self.sent += 1;
        if r.below(100) < self.loss {
            return;
        }
        let copies = if r.below(100) < self.dup { 2 } else { 1 };
        for _ in 0..copies {
            self.pipe.push((self.now + r.below(self.delay + 1), to, bytes.clone()));
        }
    }
    fn arrivals(&mut self, to: usize) -> Vec<Vec<u8>> {
        let mut now = Vec::new();
        let mut later = Vec::new();
        for p in self.pipe.drain(..) {
            if p.0 <= self.now && p.1 == to { now.push(p.2) } else { later.push(p) }
        }
        self.pipe = later;
        now
    }
}

struct Run {
    a: Peer,
    b: Peer,
    reference: u64,
    frames: u32,
}

/// Runs both peers (host owns players 0 and 2, the guest 1 and 3) to `frames`, optionally
/// tampering with the guest's state at tick `tamper_at`.
fn run(frames: u32, seed: u64, link: (u64, u64, u64), tamper_at: Option<u64>) -> Run {
    let all = script(frames, seed);
    let mut reference = sim();
    for inp in &all {
        reference.step(inp);
    }
    let mut a = Peer::new(sim(), true, vec![0, 2]);
    let mut b = Peer::new(sim(), false, vec![1, 3]);
    let mut l = Link { loss: link.0, dup: link.1, delay: link.2, pipe: Vec::new(), now: 0, sent: 0 };
    let mut r = Rng(seed ^ 0x5151);
    let mut ticks = 0u64;
    loop {
        l.now = ticks;
        let mut out_a = Vec::new();
        let mut out_b = Vec::new();
        for bytes in l.arrivals(0) {
            a.receive(&bytes, &mut out_a);
        }
        for bytes in l.arrivals(1) {
            b.receive(&bytes, &mut out_b);
        }
        if Some(ticks) == tamper_at {
            b.rb.tamper(|s| s.players[1].x = s.players[1].x + sunstill_sim::Fx::px(7));
        }
        // each peer plays its own next frame; past the end it just keeps talking
        let fa = a.rb.frame();
        let fb = b.rb.frame();
        let in_a = |f: u32| -> Vec<Input> { if f < frames { vec![all[f as usize][0], all[f as usize][2]] } else { vec![Input::default(); 2] } };
        let in_b = |f: u32| -> Vec<Input> { if f < frames { vec![all[f as usize][1], all[f as usize][3]] } else { vec![Input::default(); 2] } };
        if fa < frames {
            a.tick(&in_a(fa), &mut out_a);
        } else {
            a.tick(&in_a(fa), &mut out_a);
        }
        if fb < frames {
            b.tick(&in_b(fb), &mut out_b);
        } else {
            b.tick(&in_b(fb), &mut out_b);
        }
        for p in out_a {
            l.send(1, p, &mut r);
        }
        for p in out_b {
            l.send(0, p, &mut r);
        }
        ticks += 1;
        let done = a.rb.frontier() >= frames && b.rb.frontier() >= frames;
        if done || ticks > frames as u64 * 40 {
            break;
        }
    }
    let _ = &mut a;
    Run { a, b, reference: reference.checksum(), frames }
}

impl Run {
    fn agree(&self) {
        let ca = self.a.rb.checksum_at(self.frames).expect("host still has the final frame");
        let cb = self.b.rb.checksum_at(self.frames).expect("guest still has the final frame");
        assert_eq!(ca, cb, "the peers differ at the end");
    }
}

#[test]
fn packets_round_trip_and_garbage_is_refused() {
    let p = [
        Packet::Inputs { newest: 99, players: vec![(0, vec![1, 2, 3]), (2, vec![9])] },
        Packet::Check { frame: 30, sum: 0xdead_beef_1234 },
        Packet::NeedSnapshot { frame: 60 },
        Packet::Snapshot { frame: 90, bytes: vec![1, 2, 3, 4] },
    ];
    for k in p {
        assert_eq!(Packet::decode(&k.encode()), Some(k));
    }
    assert_eq!(Packet::decode(&[]), None);
    assert_eq!(Packet::decode(&[9, 9, 9]), None);
    assert_eq!(Packet::decode(&[1, 0, 0]), None);
    // a lie about a player number or a length never panics
    let mut r = Rng(3);
    for _ in 0..5000 {
        let n = r.below(40) as usize;
        let junk: Vec<u8> = (0..n).map(|_| r.next() as u8).collect();
        let _ = Packet::decode(&junk);
    }
}

#[test]
fn snapshots_round_trip() {
    let mut s = sim();
    let all = script(500, 1);
    for inp in &all {
        s.step(inp);
    }
    let bytes = s.save();
    let mut t = sim();
    assert!(t.load(&bytes));
    assert_eq!(s.checksum(), t.checksum());
    assert!(!t.load(&bytes[..bytes.len() - 1]), "a short snapshot is refused");
}

#[test]
fn a_clean_link_never_desyncs() {
    for seed in 1..=5 {
        let r = run(2000, seed, (0, 0, 2), None);
        r.agree();
        assert_eq!(r.a.desyncs + r.b.desyncs, 0);
        assert_eq!(r.a.rb.checksum_at(r.frames), Some(r.reference), "seed {seed}");
    }
}

#[test]
fn a_bad_link_still_agrees_with_the_reference() {
    // 25% loss, 10% duplicates, up to 8 ticks of delay, reordered
    let (mut stalls, mut rollbacks) = (0, 0);
    for seed in 1..=8 {
        let r = run(3000, seed, (25, 10, 8), None);
        r.agree();
        assert_eq!(r.a.desyncs + r.b.desyncs, 0, "seed {seed}: a false desync");
        assert_eq!(r.a.rb.checksum_at(r.frames), Some(r.reference), "seed {seed}");
        stalls += r.a.stalls + r.b.stalls;
        rollbacks += r.a.rb.rollbacks + r.b.rb.rollbacks;
    }
    eprintln!("stalls {stalls}, rollbacks {rollbacks}");
    assert!(rollbacks > 100);
}

#[test]
fn a_corrupted_guest_is_found_and_fixed_by_the_host() {
    for seed in 1..=5 {
        let r = run(3000, seed, (10, 5, 4), Some(700));
        r.agree();
        assert!(r.a.desyncs + r.b.desyncs >= 1 && r.b.resyncs >= 1, "seed {seed}: the corruption was not noticed");
        assert!(r.b.resyncs >= 1, "seed {seed}: the guest did not take the host's state");
        assert_eq!(r.b.rb.checksum_at(r.frames), Some(r.reference), "seed {seed}: the guest did not recover");
    }
}

#[test]
fn a_very_slow_link_makes_the_faster_peer_wait() {
    // 40 ticks of delay is far past the 12 frames a peer may run ahead
    let r = run(1500, 9, (5, 0, 40), None);
    r.agree();
    assert!(r.a.stalls + r.b.stalls > 0, "the peers should have had to wait");
    assert_eq!(r.a.rb.checksum_at(r.frames), Some(r.reference));
    assert_eq!(r.a.desyncs + r.b.desyncs, 0);
}
