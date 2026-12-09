//! Input-only rollback. Peers send each other only their players' inputs. Each
//! peer predicts a missing remote input as the player's last known one, and when
//! the real input arrives and differs it goes back to that frame's saved state
//! and plays forward again. State is never sent, only compared (checksums).

use crate::world::{Input, Sim, MAX_PLAYERS};
use std::collections::VecDeque;

/// How many frames back an input may arrive late.
pub const WINDOW: usize = 64;

pub struct Rollback {
    /// The state at the start of `base`, the oldest frame kept.
    saved: VecDeque<Sim>,
    base: u32,
    /// Confirmed inputs per frame from `base`, None until they arrive.
    confirmed: VecDeque<[Option<Input>; MAX_PLAYERS]>,
    /// What was actually simulated for each frame from `base`.
    used: VecDeque<[Input; MAX_PLAYERS]>,
    pub sim: Sim,
    /// The earliest frame whose used input turned out wrong.
    dirty: Option<u32>,
    pub rollbacks: u32,
    pub resimulated: u32,
}

impl Rollback {
    pub fn new(sim: Sim) -> Rollback {
        Rollback {
            base: sim.frame,
            saved: VecDeque::from([sim.clone()]),
            confirmed: VecDeque::new(),
            used: VecDeque::new(),
            sim,
            dirty: None,
            rollbacks: 0,
            resimulated: 0,
        }
    }

    pub fn frame(&self) -> u32 {
        self.sim.frame
    }

    fn slot(&mut self, frame: u32) -> Option<&mut [Option<Input>; MAX_PLAYERS]> {
        if frame < self.base {
            return None; // too late: the window is gone; callers must resync
        }
        let i = (frame - self.base) as usize;
        while self.confirmed.len() <= i {
            self.confirmed.push_back([None; MAX_PLAYERS]);
        }
        self.confirmed.get_mut(i)
    }

    /// A confirmed input for `player` at `frame` (local, or heard from a peer).
    /// Returns false if the frame is older than the window.
    pub fn confirm(&mut self, frame: u32, player: usize, input: Input) -> bool {
        let base = self.base;
        let cur = self.sim.frame;
        let Some(slot) = self.slot(frame) else { return false };
        slot[player] = Some(input);
        let i = (frame - base) as usize;
        if frame < cur {
            if let Some(used) = self.used.get(i) {
                if used[player] != input {
                    self.dirty = Some(self.dirty.map_or(frame, |d| d.min(frame)));
                }
            }
        }
        true
    }

    /// The input to simulate for a player at a frame: confirmed, else their last
    /// known one (a prediction).
    fn input_for(&self, frame: u32, player: usize) -> Input {
        let mut f = frame;
        loop {
            if f >= self.base {
                if let Some(Some(i)) = self.confirmed.get((f - self.base) as usize).map(|s| s[player]) {
                    return i;
                }
            }
            if f == 0 || f <= self.base {
                return Input::default();
            }
            f -= 1;
        }
    }

    fn inputs_for(&self, frame: u32) -> [Input; MAX_PLAYERS] {
        let mut out = [Input::default(); MAX_PLAYERS];
        for (p, o) in out.iter_mut().enumerate() {
            *o = self.input_for(frame, p);
        }
        out
    }

    /// Go back to the wrong frame and play forward again with what is now known.
    fn fix(&mut self) {
        let Some(d) = self.dirty.take() else { return };
        let target = self.sim.frame;
        let i = (d - self.base) as usize;
        self.sim = self.saved[i].clone();
        self.rollbacks += 1;
        self.used.truncate(i);
        self.saved.truncate(i + 1);
        while self.sim.frame < target {
            let f = self.sim.frame;
            let inp = self.inputs_for(f);
            self.used.push_back(inp);
            self.sim.step(&inp);
            self.saved.push_back(self.sim.clone());
            self.resimulated += 1;
        }
    }

    /// Play one frame (after fixing any wrong past), then trim old history.
    pub fn advance(&mut self) {
        self.fix();
        let f = self.sim.frame;
        let inp = self.inputs_for(f);
        self.used.push_back(inp);
        self.sim.step(&inp);
        self.saved.push_back(self.sim.clone());
        while self.saved.len() > WINDOW + 1 {
            self.saved.pop_front();
            self.used.pop_front();
            self.confirmed.pop_front();
            self.base += 1;
        }
    }

    /// Fix anything outstanding without advancing (for comparing at a frame).
    pub fn settle(&mut self) {
        self.fix();
    }
}
