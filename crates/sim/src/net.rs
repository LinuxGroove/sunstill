//! The netcode above rollback: what peers say to each other, and what to do when they
//! disagree. It speaks in plain byte packets, so any transport (iroh's QUIC datagrams,
//! a WebSocket, a test link that drops and reorders) can carry them.
//!
//! * `Inputs`: each tick, every local player's last `REDUNDANCY` inputs, so a lost
//!   packet costs nothing as long as one of the next few arrives.
//! * `Check`: a checksum of a final state every `CHECK_EVERY` frames.
//! * `NeedSnapshot` / `Snapshot`: when checksums differ, the host's state at that frame
//!   replaces the guest's, and the guest plays forward again. The host is the referee.

use crate::rollback::Rollback;
use crate::world::{Input, Sim, MAX_PLAYERS};
use std::collections::BTreeMap;

pub const REDUNDANCY: usize = 16;
pub const CHECK_EVERY: u32 = 30;
/// The most frames a peer runs ahead of the oldest input it is still waiting for.
pub const MAX_AHEAD: u32 = 12;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Packet {
    /// For each local player: the inputs for the frames ending at `newest` (oldest first).
    Inputs { newest: u32, players: Vec<(u8, Vec<u8>)> },
    Check { frame: u32, sum: u64 },
    NeedSnapshot { frame: u32 },
    Snapshot { frame: u32, bytes: Vec<u8> },
}

impl Packet {
    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::new();
        match self {
            Packet::Inputs { newest, players } => {
                o.push(1);
                o.extend_from_slice(&newest.to_le_bytes());
                o.push(players.len() as u8);
                for (p, bits) in players {
                    o.push(*p);
                    o.push(bits.len() as u8);
                    o.extend_from_slice(bits);
                }
            }
            Packet::Check { frame, sum } => {
                o.push(2);
                o.extend_from_slice(&frame.to_le_bytes());
                o.extend_from_slice(&sum.to_le_bytes());
            }
            Packet::NeedSnapshot { frame } => {
                o.push(3);
                o.extend_from_slice(&frame.to_le_bytes());
            }
            Packet::Snapshot { frame, bytes } => {
                o.push(4);
                o.extend_from_slice(&frame.to_le_bytes());
                o.extend_from_slice(bytes);
            }
        }
        o
    }

    /// None for anything malformed: a peer must never be able to crash another.
    pub fn decode(b: &[u8]) -> Option<Packet> {
        let u32_at = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) };
        match *b.first()? {
            1 => {
                let newest = u32_at(1)?;
                let n = *b.get(5)? as usize;
                let (mut at, mut players) = (6usize, Vec::new());
                for _ in 0..n {
                    let p = *b.get(at)?;
                    let len = *b.get(at + 1)? as usize;
                    let bits = b.get(at + 2..at + 2 + len)?.to_vec();
                    if p as usize >= MAX_PLAYERS || len > REDUNDANCY {
                        return None;
                    }
                    players.push((p, bits));
                    at += 2 + len;
                }
                (at == b.len()).then_some(Packet::Inputs { newest, players })
            }
            2 => Some(Packet::Check { frame: u32_at(1)?, sum: u64::from_le_bytes(b.get(5..13)?.try_into().ok()?) }).filter(|_| b.len() == 13),
            3 => Some(Packet::NeedSnapshot { frame: u32_at(1)? }).filter(|_| b.len() == 5),
            4 => Some(Packet::Snapshot { frame: u32_at(1)?, bytes: b.get(5..)?.to_vec() }),
            _ => None,
        }
    }
}

pub struct Peer {
    pub rb: Rollback,
    pub is_host: bool,
    /// The players this peer controls.
    pub mine: Vec<usize>,
    /// Their inputs, frame by frame, kept for the redundancy.
    sent: Vec<Vec<u8>>,
    remote_checks: BTreeMap<u32, u64>,
    sent_checks: u32,
    pub desyncs: u32,
    pub resyncs: u32,
    pub stalls: u32,
}

impl Peer {
    pub fn new(sim: Sim, is_host: bool, mine: Vec<usize>) -> Peer {
        let n = mine.len();
        Peer { rb: Rollback::new(sim), is_host, mine, sent: vec![Vec::new(); n], remote_checks: BTreeMap::new(), sent_checks: 0, desyncs: 0, resyncs: 0, stalls: 0 }
    }

    /// One frame of this peer's life: take the local inputs for it, play it if the others
    /// are not too far behind, and give back the packets to send. `local` is in the same
    /// order as `mine`. Returns whether the frame was played.
    pub fn tick(&mut self, local: &[Input], out: &mut Vec<Vec<u8>>) -> bool {
        let f = self.rb.frame();
        let behind = f.saturating_sub(self.rb.frontier());
        let go = behind < MAX_AHEAD;
        if go {
            for (k, &p) in self.mine.iter().enumerate() {
                self.rb.confirm(f, p, local[k]);
                if self.sent[k].len() == f as usize {
                    self.sent[k].push(local[k].bits());
                }
            }
            self.rb.advance();
        } else {
            self.stalls += 1;
        }
        let newest = self.sent.first().map_or(0, |s| s.len() as u32).saturating_sub(1);
        if !self.mine.is_empty() && !self.sent[0].is_empty() {
            let players = self
                .mine
                .iter()
                .enumerate()
                .map(|(k, &p)| {
                    let from = (newest as usize + 1).saturating_sub(REDUNDANCY);
                    (p as u8, self.sent[k][from..=newest as usize].to_vec())
                })
                .collect();
            out.push(Packet::Inputs { newest, players }.encode());
        }
        // checksums of final states (a late input may have made the saved states stale first)
        self.rb.settle();
        let front = self.rb.frontier();
        while (self.sent_checks + 1) * CHECK_EVERY <= front {
            self.sent_checks += 1;
            let frame = self.sent_checks * CHECK_EVERY;
            if let Some(sum) = self.rb.checksum_at(frame) {
                out.push(Packet::Check { frame, sum }.encode());
            }
        }
        self.compare(out);
        go
    }

    fn compare(&mut self, out: &mut Vec<Vec<u8>>) {
        self.rb.settle();
        let front = self.rb.frontier();
        let due: Vec<u32> = self.remote_checks.keys().copied().filter(|&f| f <= front).collect();
        for f in due {
            let theirs = self.remote_checks.remove(&f).unwrap();
            match self.rb.checksum_at(f) {
                Some(mine) if mine != theirs => {
                    self.desyncs += 1;
                    if self.is_host {
                        if let Some(s) = self.rb.state_at(f) {
                            out.push(Packet::Snapshot { frame: f, bytes: s.save() }.encode());
                        }
                    } else {
                        out.push(Packet::NeedSnapshot { frame: f }.encode());
                    }
                }
                _ => {}
            }
        }
    }

    /// Something arrived from the other peer.
    pub fn receive(&mut self, bytes: &[u8], out: &mut Vec<Vec<u8>>) {
        let Some(pkt) = Packet::decode(bytes) else { return };
        match pkt {
            Packet::Inputs { newest, players } => {
                for (p, bits) in players {
                    let p = p as usize;
                    if self.mine.contains(&p) {
                        continue; // a peer cannot speak for my players
                    }
                    let first = (newest as usize + 1).saturating_sub(bits.len());
                    for (i, b) in bits.iter().enumerate() {
                        self.rb.confirm((first + i) as u32, p, Input::from_bits(*b));
                    }
                }
            }
            Packet::Check { frame, sum } => {
                self.remote_checks.insert(frame, sum);
                self.compare(out);
            }
            Packet::NeedSnapshot { frame } => {
                if self.is_host {
                    if let Some(s) = self.rb.state_at(frame) {
                        if frame <= self.rb.frontier() {
                            out.push(Packet::Snapshot { frame, bytes: s.save() }.encode());
                        }
                    }
                }
            }
            Packet::Snapshot { frame, bytes } => {
                if !self.is_host {
                    // the host's state replaces ours at that frame
                    let mut s = self.rb.state_at(frame).cloned();
                    if let Some(mut s) = s.take() {
                        if s.load(&bytes) && s.frame == frame && self.rb.resync(s) {
                            self.resyncs += 1;
                        }
                    }
                }
            }
        }
    }
}
