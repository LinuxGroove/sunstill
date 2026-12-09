//! The world: a course of tiles, up to four players, walkers, coins. Everything
//! here is a pure function of the previous state and the frame's inputs.

use crate::fx::Fx;
use std::sync::Arc;

pub const MAX_PLAYERS: usize = 4;
pub const TILE: i32 = 16;

const PLAYER_W: i32 = 12;
const PLAYER_H: i32 = 28;
const WALKER_W: i32 = 14;
const WALKER_H: i32 = 12;

const RUN_SPEED: Fx = Fx::ratio(3, 2); // 1.5 px a frame, 90 px a second
const ACCEL: Fx = Fx::ratio(1, 8);
const FRICTION: Fx = Fx::ratio(1, 6);
const GRAVITY: Fx = Fx::ratio(7, 20);
const JUMP_SPEED: Fx = Fx::ratio(52, 10);
const JUMP_CUT: Fx = Fx::ratio(1, 2);
const MAX_FALL: Fx = Fx::ratio(45, 10);
const COYOTE: u8 = 6;
const BUFFER: u8 = 6;
const BOUNCE: Fx = Fx::ratio(40, 10);
const BUBBLE_FRAMES: u16 = 480; // 8 seconds
const BUBBLE_SPEED: Fx = Fx::ratio(7, 10);
const BUBBLE_RISE: Fx = Fx::ratio(3, 20);
const INVULNERABLE: u8 = 90;
const THROW_X: Fx = Fx::ratio(24, 10);
const THROW_Y: Fx = Fx::ratio(30, 10);
const REGRAB: u8 = 20;
pub const START_LIVES: i32 = 5;
/// How many tiles a lantern's light reaches.
const LIGHT: i32 = 4;

pub const ALIVE: u8 = 0;
pub const BUBBLE: u8 = 1;
pub const CARRIED: u8 = 2;

/// One player's controls for one frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub grab: bool,
}

impl Input {
    pub fn bits(self) -> u8 {
        (self.left as u8) | (self.right as u8) << 1 | (self.jump as u8) << 2 | (self.grab as u8) << 3
    }
    pub fn from_bits(b: u8) -> Input {
        Input { left: b & 1 != 0, right: b & 2 != 0, jump: b & 4 != 0, grab: b & 8 != 0 }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Player {
    pub joined: bool,
    pub x: Fx,
    pub y: Fx,
    pub vx: Fx,
    pub vy: Fx,
    pub ground: bool,
    pub coyote: u8,
    pub buffer: u8,
    pub held_jump: bool,
    pub face: i8,
    pub coins: u16,
    pub spawn: (i32, i32),
    /// ALIVE, BUBBLE (floating, waiting for a partner's touch) or CARRIED.
    pub state: u8,
    pub timer: u16,
    pub inv: u8,
    pub carried_by: i8,
    pub carrying: i8,
    pub held_grab: bool,
    pub thrown: u8,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Walker {
    pub x: Fx,
    pub y: Fx,
    pub vx: Fx,
    pub vy: Fx,
    pub pause: u8,
    /// 0 a Mossback (a friend), 1 a Gloomling (bites; light and a stomp both end it).
    pub kind: u8,
    pub alive: bool,
}

/// What a walker's behavior is told after the world has moved it this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Decision {
    /// Horizontal speed, raw fixed-point (see `Fx`).
    pub vx: i32,
    /// Frames left to stand still.
    pub pause: u32,
    pub hit_wall: bool,
    pub at_edge: bool,
    /// A fresh number from the sim's own generator.
    pub roll: u32,
}

/// The decisions of a creature that walks: pure, with no state of its own, so the
/// sim's saved state is all there is to roll back. Implemented natively and by Luau.
pub trait Behavior {
    /// Returns the new (vx, pause).
    fn decide(&self, d: Decision) -> (i32, u32);
}

/// The built-in Mossback: turn at walls and edges, now and then stop for a moment.
pub struct Native;
impl Behavior for Native {
    fn decide(&self, d: Decision) -> (i32, u32) {
        let mut vx = d.vx;
        let mut pause = d.pause;
        if d.hit_wall || d.at_edge {
            vx = -vx;
        }
        if d.roll % 240 == 0 {
            pause = 30;
        }
        (vx, pause)
    }
}

#[derive(Clone)]
pub struct Sim {
    pub frame: u32,
    pub cols: i32,
    pub rows: i32,
    /// Row-major tiles: b'#' ground, b'B' brick, b'?' gift block, b'.' air.
    pub tiles: Vec<u8>,
    pub players: [Player; MAX_PLAYERS],
    pub walkers: Vec<Walker>,
    /// Coins still to take, as (col, row) pairs in a fixed order.
    pub coins: Vec<(i32, i32)>,
    /// Shared by everyone: a bubble that times out costs one.
    pub lives: i32,
    /// Where bubbles that time out come back: the last lantern lit.
    pub checkpoint: (i32, i32),
    pub cleared: bool,
    pub failed: bool,
    /// Assist: bubbles drift toward the nearest partner by themselves.
    pub assist: bool,
    pub rng: u32,
    /// Not part of the state: the code that decides what walkers do.
    pub behavior: Arc<dyn Behavior + Send + Sync>,
}

impl Sim {
    /// Builds a course from rows of letters: `#` ground, `B` brick, `?` gift block,
    /// `o` coin, `m` Mossback, `.` air. Players start at the left, joined by `join`.
    pub fn from_course(course: &str, seed: u32) -> Sim {
        let rows: Vec<&str> = course.lines().filter(|l| !l.is_empty()).collect();
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0) as i32;
        let mut tiles = vec![b'.'; (cols as usize) * rows.len()];
        let (mut walkers, mut coins) = (Vec::new(), Vec::new());
        for (r, line) in rows.iter().enumerate() {
            for (c, ch) in line.bytes().enumerate() {
                match ch {
                    b'#' | b'B' | b'?' | b'T' | b'L' | b'G' => tiles[r * cols as usize + c] = ch,
                    b'o' => coins.push((c as i32, r as i32)),
                    b'm' | b'g' => walkers.push(Walker {
                        x: Fx::px(c as i32 * TILE),
                        y: Fx::px((r as i32 + 1) * TILE - WALKER_H),
                        vx: -Fx::ratio(2, 5),
                        vy: Fx::ZERO,
                        pause: 0,
                        kind: (ch == b'g') as u8,
                        alive: true,
                    }),
                    _ => {}
                }
            }
        }
        let blank = |i: usize| Player {
            joined: false,
            x: Fx::px(2 * TILE + i as i32 * 14),
            y: Fx::px(2 * TILE),
            vx: Fx::ZERO,
            vy: Fx::ZERO,
            ground: false,
            coyote: 0,
            buffer: 0,
            held_jump: false,
            face: 1,
            coins: 0,
            spawn: (2 * TILE + i as i32 * 14, 2 * TILE),
            state: ALIVE,
            timer: 0,
            inv: 0,
            carried_by: -1,
            carrying: -1,
            held_grab: false,
            thrown: 0,
        };
        Sim {
            frame: 0,
            cols,
            rows: rows.len() as i32,
            tiles,
            players: [blank(0), blank(1), blank(2), blank(3)],
            walkers,
            coins,
            lives: START_LIVES,
            checkpoint: (2 * TILE, 2 * TILE),
            cleared: false,
            failed: false,
            assist: false,
            rng: seed | 1,
            behavior: Arc::new(Native),
        }
    }

    pub fn with_behavior(mut self, b: Arc<dyn Behavior + Send + Sync>) -> Sim {
        self.behavior = b;
        self
    }

    pub fn join(&mut self, i: usize) {
        self.players[i].joined = true;
    }

    fn solid_at(&self, col: i32, row: i32) -> bool {
        if col < 0 {
            return true;
        }
        if col >= self.cols || row < 0 || row >= self.rows {
            return false;
        }
        matches!(self.tiles[(row * self.cols + col) as usize], b'#' | b'B' | b'?' | b'X')
    }

    fn overlaps_solid(&self, x: Fx, y: Fx, w: i32, h: i32) -> bool {
        let (x0, y0) = (x.floor(), y.floor());
        let (c0, c1) = (x0.div_euclid(TILE), (x0 + w - 1).div_euclid(TILE));
        let (r0, r1) = (y0.div_euclid(TILE), (y0 + h - 1).div_euclid(TILE));
        (r0..=r1).any(|r| (c0..=c1).any(|c| self.solid_at(c, r)))
    }

    /// Moves a box by (dx, dy) one axis at a time, stopping at solids.
    /// Returns (hit_x, hit_y_down, hit_y_up).
    fn move_box(&self, x: &mut Fx, y: &mut Fx, dx: Fx, dy: Fx, w: i32, h: i32) -> (bool, bool, bool) {
        let (mut hx, mut hd, mut hu) = (false, false, false);
        // one pixel at a time keeps this exact and simple
        let steps_x = dx.0.abs() >> crate::fx::SHIFT;
        let sx = dx.signum();
        let mut remain = dx.0.abs() & (crate::fx::ONE - 1);
        let mut n = steps_x;
        loop {
            let step = if n > 0 { Fx::px(1) } else if remain > 0 { Fx(remain) } else { break };
            let nx = *x + Fx(step.0 * sx);
            if self.overlaps_solid(nx, *y, w, h) {
                hx = true;
                break;
            }
            *x = nx;
            if n > 0 { n -= 1 } else { remain = 0 }
        }
        let steps_y = dy.0.abs() >> crate::fx::SHIFT;
        let sy = dy.signum();
        let mut remain = dy.0.abs() & (crate::fx::ONE - 1);
        let mut n = steps_y;
        loop {
            let step = if n > 0 { Fx::px(1) } else if remain > 0 { Fx(remain) } else { break };
            let ny = *y + Fx(step.0 * sy);
            if self.overlaps_solid(*x, ny, w, h) {
                if sy > 0 { hd = true } else { hu = true }
                break;
            }
            *y = ny;
            if n > 0 { n -= 1 } else { remain = 0 }
        }
        (hx, hd, hu)
    }

    fn next_rng(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    /// One 1/60 s step.
    pub fn step(&mut self, inputs: &[Input; MAX_PLAYERS]) {
        for i in 0..MAX_PLAYERS {
            if self.players[i].joined && self.players[i].state == ALIVE {
                self.handle_grab(i, inputs[i]);
            }
        }
        for i in 0..MAX_PLAYERS {
            if !self.players[i].joined {
                continue;
            }
            match self.players[i].state {
                ALIVE => {
                    self.step_player(i, inputs[i]);
                    self.touch_tiles(i);
                }
                BUBBLE => self.step_bubble(i, inputs[i]),
                _ => {}
            }
            let p = &mut self.players[i];
            p.inv = p.inv.saturating_sub(1);
            p.thrown = p.thrown.saturating_sub(1);
        }
        // the carried ride on their carrier, after everyone has moved
        for i in 0..MAX_PLAYERS {
            if self.players[i].joined && self.players[i].state == CARRIED {
                self.step_carried(i, inputs[i]);
            }
        }
        self.step_walkers();
        self.take_coins();
        self.frame += 1;
    }

    fn tile_at(&self, col: i32, row: i32) -> u8 {
        if col < 0 || col >= self.cols || row < 0 || row >= self.rows {
            return b'.';
        }
        self.tiles[(row * self.cols + col) as usize]
    }

    /// Does any tile of this kind touch the player's box (shrunk by `shrink` px)?
    fn touches(&self, i: usize, kind: u8, shrink: i32) -> Option<(i32, i32)> {
        let p = &self.players[i];
        let (x0, y0) = (p.x.floor() + shrink, p.y.floor() + shrink);
        let (x1, y1) = (p.x.floor() + PLAYER_W - 1 - shrink, p.y.floor() + PLAYER_H - 1 - shrink);
        for r in y0.div_euclid(TILE)..=y1.div_euclid(TILE) {
            for c in x0.div_euclid(TILE)..=x1.div_euclid(TILE) {
                if self.tile_at(c, r) == kind {
                    return Some((c, r));
                }
            }
        }
        None
    }

    /// Thorns hurt, a lantern is a checkpoint, the arch ends the course.
    fn touch_tiles(&mut self, i: usize) {
        if self.players[i].inv == 0 && self.touches(i, b'T', 3).is_some() {
            self.to_bubble(i, false);
            return;
        }
        if let Some((c, r)) = self.touches(i, b'L', 0) {
            self.checkpoint = (c * TILE, (r + 1) * TILE - PLAYER_H);
        }
        if self.touches(i, b'G', 0).is_some() {
            self.cleared = true;
        }
    }

    fn drop_links(&mut self, i: usize) {
        let (by, with) = (self.players[i].carried_by, self.players[i].carrying);
        if by >= 0 {
            self.players[by as usize].carrying = -1;
            self.players[i].carried_by = -1;
        }
        if with >= 0 {
            let w = with as usize;
            self.players[w].carried_by = -1;
            self.players[w].state = ALIVE;
            self.players[w].thrown = REGRAB;
            self.players[i].carrying = -1;
        }
    }

    /// Into a bubble: from thorns, a pit or a hit. `force` ignores the moment of grace.
    fn to_bubble(&mut self, i: usize, force: bool) {
        if self.players[i].state != ALIVE || (self.players[i].inv > 0 && !force) {
            return;
        }
        self.drop_links(i);
        let p = &mut self.players[i];
        p.state = BUBBLE;
        p.timer = 0;
        p.vx = Fx::ZERO;
        p.vy = Fx::ZERO;
    }

    fn handle_grab(&mut self, i: usize, inp: Input) {
        let pressed = inp.grab && !self.players[i].held_grab;
        self.players[i].held_grab = inp.grab;
        if !pressed {
            return;
        }
        let me = self.players[i].clone();
        if me.carrying >= 0 {
            // throw
            let j = me.carrying as usize;
            let face = me.face as i32;
            let o = &mut self.players[j];
            o.state = ALIVE;
            o.carried_by = -1;
            o.thrown = REGRAB;
            o.vx = Fx(THROW_X.0 * face);
            o.vy = -THROW_Y;
            o.held_grab = true;
            self.players[i].carrying = -1;
            return;
        }
        for j in 0..MAX_PLAYERS {
            let o = &self.players[j];
            if j == i || !o.joined || o.state != ALIVE || o.carried_by >= 0 || o.carrying >= 0 || o.thrown > 0 {
                continue;
            }
            let reach = 4;
            let near = o.x.floor() < me.x.floor() + PLAYER_W + reach
                && o.x.floor() + PLAYER_W > me.x.floor() - reach
                && o.y.floor() < me.y.floor() + PLAYER_H + reach
                && o.y.floor() + PLAYER_H > me.y.floor() - reach;
            if near {
                let o = &mut self.players[j];
                o.state = CARRIED;
                o.carried_by = i as i8;
                o.vx = Fx::ZERO;
                o.vy = Fx::ZERO;
                self.players[i].carrying = j as i8;
                return;
            }
        }
    }

    fn step_carried(&mut self, j: usize, inp: Input) {
        let by = self.players[j].carried_by;
        if by < 0 || self.players[by as usize].state != ALIVE {
            self.players[j].state = ALIVE;
            self.players[j].carried_by = -1;
            self.players[j].thrown = REGRAB;
            return;
        }
        let c = self.players[by as usize].clone();
        let struggle = inp.jump && !self.players[j].held_jump;
        self.players[j].held_jump = inp.jump;
        let o = &mut self.players[j];
        if struggle {
            // wriggle free
            o.state = ALIVE;
            o.carried_by = -1;
            o.thrown = REGRAB;
            o.vy = -Fx(JUMP_SPEED.0 * 4 / 5);
            self.players[by as usize].carrying = -1;
            return;
        }
        o.x = c.x;
        o.y = c.y - Fx::px(PLAYER_H);
        o.face = c.face;
    }

    fn step_bubble(&mut self, i: usize, inp: Input) {
        let mut p = self.players[i].clone();
        p.timer = p.timer.saturating_add(1);
        let mut dir = inp.right as i32 - inp.left as i32;
        let mut up = inp.jump;
        if self.assist && p.timer > 60 {
            // drift toward the nearest partner who is up and about
            let mut best: Option<(i32, i32, i32)> = None;
            for j in 0..MAX_PLAYERS {
                let o = &self.players[j];
                if j != i && o.joined && o.state == ALIVE {
                    let d = (o.x.floor() - p.x.floor()).abs() + (o.y.floor() - p.y.floor()).abs();
                    if best.map_or(true, |b| d < b.0) {
                        best = Some((d, o.x.floor() - p.x.floor(), o.y.floor() - p.y.floor()));
                    }
                }
            }
            if let Some((_, dx, dy)) = best {
                dir = dx.signum();
                up = dy < 0;
            }
        }
        p.vx = Fx(p.vx.0 + (BUBBLE_SPEED.0 * dir - p.vx.0) / 8);
        p.vy = Fx(p.vy.0 + ((if up { -BUBBLE_SPEED.0 } else { -BUBBLE_RISE.0 }) - p.vy.0) / 8);
        let (mut x, mut y) = (p.x, p.y);
        self.move_box(&mut x, &mut y, p.vx, p.vy, PLAYER_W, PLAYER_H);
        p.x = x;
        p.y = y;
        // a partner's touch pops it
        let rescued = (0..MAX_PLAYERS).any(|j| {
            let o = &self.players[j];
            j != i
                && o.joined
                && o.state == ALIVE
                && o.x.floor() < p.x.floor() + PLAYER_W
                && o.x.floor() + PLAYER_W > p.x.floor()
                && o.y.floor() < p.y.floor() + PLAYER_H
                && o.y.floor() + PLAYER_H > p.y.floor()
        });
        if rescued {
            p.state = ALIVE;
            p.timer = 0;
            p.inv = INVULNERABLE;
        } else if p.timer >= BUBBLE_FRAMES {
            // it times out: a shared life, back at the lantern
            self.lives -= 1;
            if self.lives < 0 {
                self.failed = true;
            }
            p.state = ALIVE;
            p.timer = 0;
            p.inv = INVULNERABLE;
            p.x = Fx::px(self.checkpoint.0 + i as i32 * 14);
            p.y = Fx::px(self.checkpoint.1);
            p.vx = Fx::ZERO;
            p.vy = Fx::ZERO;
        }
        self.players[i] = p;
    }

    fn step_player(&mut self, i: usize, inp: Input) {
        let mut p = self.players[i].clone();
        let dir = inp.right as i32 - inp.left as i32;
        if dir != 0 {
            p.face = dir as i8;
            p.vx += Fx(ACCEL.0 * dir);
            p.vx = p.vx.clamp(-RUN_SPEED, RUN_SPEED);
        } else if p.vx.abs() <= FRICTION {
            p.vx = Fx::ZERO;
        } else {
            p.vx -= Fx(FRICTION.0 * p.vx.signum());
        }
        // coyote time and jump buffer
        p.coyote = if p.ground { COYOTE } else { p.coyote.saturating_sub(1) };
        let pressed = inp.jump && !p.held_jump;
        p.buffer = if pressed { BUFFER } else { p.buffer.saturating_sub(1) };
        if p.buffer > 0 && p.coyote > 0 {
            p.vy = -JUMP_SPEED;
            p.buffer = 0;
            p.coyote = 0;
        }
        if !inp.jump && p.vy < Fx::ZERO {
            p.vy = Fx(p.vy.0 * JUMP_CUT.0 / crate::fx::ONE);
        }
        p.held_jump = inp.jump;
        p.vy = (p.vy + GRAVITY).clamp(-JUMP_SPEED, MAX_FALL);
        let (mut x, mut y) = (p.x, p.y);
        let (hx, hd, hu) = self.move_box(&mut x, &mut y, p.vx, p.vy, PLAYER_W, PLAYER_H);
        p.x = x;
        p.y = y;
        if hx {
            p.vx = Fx::ZERO;
        }
        p.ground = hd;
        if hu {
            self.bump(i, &mut p);
        }
        if hd || hu {
            p.vy = Fx::ZERO;
        }
        // head bounce: land on another player's head
        if p.vy > Fx::ZERO {
            for j in 0..MAX_PLAYERS {
                if j == i || !self.players[j].joined || self.players[j].state != ALIVE {
                    continue;
                }
                let o = &self.players[j];
                let feet = p.y.floor() + PLAYER_H;
                let head = o.y.floor();
                let overlap_x = p.x.floor() < o.x.floor() + PLAYER_W && p.x.floor() + PLAYER_W > o.x.floor();
                if overlap_x && feet >= head && feet <= head + 6 {
                    p.vy = if inp.jump { -JUMP_SPEED - BOUNCE } else { -BOUNCE };
                    break;
                }
            }
        }
        // pits: back to the spawn
        let pit = p.y.floor() > self.rows * TILE + 64;
        if pit {
            p.y = Fx::px(self.rows * TILE - 40);
            p.vx = Fx::ZERO;
            p.vy = Fx::ZERO;
        }
        self.players[i] = p;
        if pit {
            self.to_bubble(i, true);
        }
    }

    /// Whether a lit lantern is near enough to a walker to fade it.
    fn lit(&self, w: &Walker) -> bool {
        let (wc, wr) = (w.x.floor().div_euclid(TILE), w.y.floor().div_euclid(TILE));
        (-LIGHT..=LIGHT).any(|dr| (-LIGHT..=LIGHT).any(|dc| self.tile_at(wc + dc, wr + dr) == b'L'))
    }

    /// A head against the tile above: a gift block gives a coin and goes quiet,
    /// a brick breaks.
    fn bump(&mut self, _i: usize, p: &mut Player) {
        let row = (p.y.floor() - 1).div_euclid(TILE);
        let mid = p.x.floor() + PLAYER_W / 2;
        let col = mid.div_euclid(TILE);
        if row < 0 || row >= self.rows || col < 0 || col >= self.cols {
            return;
        }
        let at = (row * self.cols + col) as usize;
        match self.tiles[at] {
            b'?' => {
                self.tiles[at] = b'X';
                p.coins += 1;
            }
            b'B' => self.tiles[at] = b'.',
            _ => {}
        }
    }

    fn step_walkers(&mut self) {
        for k in 0..self.walkers.len() {
            let mut w = self.walkers[k].clone();
            if !w.alive {
                continue;
            }
            if w.kind == 1 && self.lit(&w) {
                w.alive = false; // light fades a Gloomling
                self.walkers[k] = w;
                continue;
            }
            if w.pause > 0 {
                w.pause -= 1;
            } else {
                let roll = self.next_rng();
                w.vy = (w.vy + GRAVITY).clamp(-MAX_FALL, MAX_FALL);
                let (mut x, mut y) = (w.x, w.y);
                let (hit_wall, hd, _) = self.move_box(&mut x, &mut y, w.vx, w.vy, WALKER_W, WALKER_H);
                w.x = x;
                w.y = y;
                let mut at_edge = false;
                if hd {
                    w.vy = Fx::ZERO;
                    let ahead = w.x.floor() + if w.vx > Fx::ZERO { WALKER_W + 1 } else { -1 };
                    let below = (w.y.floor() + WALKER_H + 1).div_euclid(TILE);
                    at_edge = !self.solid_at(ahead.div_euclid(TILE), below);
                }
                let (vx, pause) = self.behavior.decide(Decision { vx: w.vx.0, pause: w.pause as u32, hit_wall, at_edge, roll });
                w.vx = Fx(vx);
                w.pause = pause.min(255) as u8;
            }
            // a Mossback is a friend: players bounce on it. A Gloomling bites from the
            // side and gives way to a stomp.
            for i in 0..MAX_PLAYERS {
                let p = &self.players[i];
                if !p.joined || p.state != ALIVE {
                    continue;
                }
                let overlap_x = p.x.floor() < w.x.floor() + WALKER_W && p.x.floor() + PLAYER_W > w.x.floor();
                let feet = p.y.floor() + PLAYER_H;
                let stomp = p.vy > Fx::ZERO && feet >= w.y.floor() && feet <= w.y.floor() + 8;
                if overlap_x && stomp {
                    self.players[i].vy = -BOUNCE;
                    if w.kind == 1 {
                        w.alive = false;
                    }
                } else if w.kind == 1 && overlap_x && p.y.floor() < w.y.floor() + WALKER_H && feet > w.y.floor() {
                    self.to_bubble(i, false);
                }
            }
            self.walkers[k] = w;
        }
    }

    fn take_coins(&mut self) {
        let mut taken: Vec<usize> = Vec::new();
        for (k, &(c, r)) in self.coins.iter().enumerate() {
            for i in 0..MAX_PLAYERS {
                let p = &self.players[i];
                if !p.joined || p.state == BUBBLE {
                    continue;
                }
                let (px, py) = (p.x.floor(), p.y.floor());
                if px < (c + 1) * TILE && px + PLAYER_W > c * TILE && py < (r + 1) * TILE && py + PLAYER_H > r * TILE {
                    self.players[i].coins += 1;
                    taken.push(k);
                    break;
                }
            }
        }
        for k in taken.into_iter().rev() {
            self.coins.remove(k);
        }
    }

    /// The changing part of the state as bytes, for a resync. The course and the behavior
    /// are not included: every peer already has them.
    pub fn save(&self) -> Vec<u8> {
        let mut o = Vec::new();
        let mut w = |v: i32| o.extend_from_slice(&v.to_le_bytes());
        w(self.frame as i32);
        w(self.rng as i32);
        for p in &self.players {
            for v in [p.joined as i32, p.x.0, p.y.0, p.vx.0, p.vy.0, p.ground as i32, p.coyote as i32, p.buffer as i32, p.held_jump as i32, p.face as i32, p.coins as i32, p.state as i32, p.timer as i32, p.inv as i32, p.carried_by as i32, p.carrying as i32, p.held_grab as i32, p.thrown as i32] {
                w(v);
            }
        }
        for v in [self.lives, self.checkpoint.0, self.checkpoint.1, self.cleared as i32, self.failed as i32] {
            w(v);
        }
        w(self.walkers.len() as i32);
        for k in &self.walkers {
            for v in [k.x.0, k.y.0, k.vx.0, k.vy.0, k.pause as i32, k.kind as i32, k.alive as i32] {
                w(v);
            }
        }
        w(self.coins.len() as i32);
        for &(c, r) in &self.coins {
            w(c);
            w(r);
        }
        o.extend_from_slice(&self.tiles);
        o
    }

    /// Replaces the changing part of this sim with saved bytes. Returns false (and
    /// leaves the sim as it was) if the bytes do not fit this course.
    pub fn load(&mut self, bytes: &[u8]) -> bool {
        let at = std::cell::Cell::new(0usize);
        let r = || -> Option<i32> {
            let b = bytes.get(at.get()..at.get() + 4)?;
            at.set(at.get() + 4);
            Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let mut next = self.clone();
        let ok = (|| -> Option<()> {
            next.frame = r()? as u32;
            next.rng = r()? as u32;
            for p in next.players.iter_mut() {
                p.joined = r()? != 0;
                p.x = Fx(r()?);
                p.y = Fx(r()?);
                p.vx = Fx(r()?);
                p.vy = Fx(r()?);
                p.ground = r()? != 0;
                p.coyote = r()? as u8;
                p.buffer = r()? as u8;
                p.held_jump = r()? != 0;
                p.face = r()? as i8;
                p.coins = r()? as u16;
                p.state = r()? as u8;
                p.timer = r()? as u16;
                p.inv = r()? as u8;
                p.carried_by = r()? as i8;
                p.carrying = r()? as i8;
                p.held_grab = r()? != 0;
                p.thrown = r()? as u8;
            }
            next.lives = r()?;
            next.checkpoint = (r()?, r()?);
            next.cleared = r()? != 0;
            next.failed = r()? != 0;
            let n = r()?;
            if n < 0 || n as usize != next.walkers.len() {
                return None;
            }
            for k in next.walkers.iter_mut() {
                k.x = Fx(r()?);
                k.y = Fx(r()?);
                k.vx = Fx(r()?);
                k.vy = Fx(r()?);
                k.pause = r()? as u8;
                k.kind = r()? as u8;
                k.alive = r()? != 0;
            }
            let n = r()?;
            if n < 0 || n > 65_536 {
                return None;
            }
            next.coins.clear();
            for _ in 0..n {
                let c = r()?;
                let rr = r()?;
                next.coins.push((c, rr));
            }
            let n = next.tiles.len();
            let t = bytes.get(at.get()..at.get() + n)?;
            next.tiles.copy_from_slice(t);
            at.set(at.get() + n);
            Some(())
        })()
        .is_some();
        if ok && at.get() == bytes.len() {
            *self = next;
            true
        } else {
            false
        }
    }

    /// A 64-bit FNV-1a hash of everything that matters, in a fixed order.
    pub fn checksum(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut eat = |v: i64| {
            for b in v.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        };
        eat(self.frame as i64);
        eat(self.rng as i64);
        for p in &self.players {
            eat(p.joined as i64);
            eat(p.x.0 as i64);
            eat(p.y.0 as i64);
            eat(p.vx.0 as i64);
            eat(p.vy.0 as i64);
            eat(p.ground as i64);
            eat(p.coyote as i64);
            eat(p.buffer as i64);
            eat(p.held_jump as i64);
            eat(p.face as i64);
            eat(p.coins as i64);
            for v in [p.state as i64, p.timer as i64, p.inv as i64, p.carried_by as i64, p.carrying as i64, p.held_grab as i64, p.thrown as i64] {
                eat(v);
            }
        }
        for v in [self.lives as i64, self.checkpoint.0 as i64, self.checkpoint.1 as i64, self.cleared as i64, self.failed as i64] {
            eat(v);
        }
        for w in &self.walkers {
            eat(w.x.0 as i64);
            eat(w.y.0 as i64);
            eat(w.vx.0 as i64);
            eat(w.vy.0 as i64);
            eat(w.pause as i64);
            eat(w.kind as i64);
            eat(w.alive as i64);
        }
        eat(self.coins.len() as i64);
        for &(c, r) in &self.coins {
            eat((c * 4096 + r) as i64);
        }
        for &t in &self.tiles {
            eat(t as i64);
        }
        h
    }
}
