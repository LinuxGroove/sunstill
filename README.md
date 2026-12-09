# Sunstill

A co-op platformer on Potluck: 3D characters, 2D rules, a story about the day the sun stopped, and courses and worlds that players make and share on the Potluck market.

The plan, story, mockups and demo live in [game-ideas, idea 30](https://github.com/LinuxGroove/game-ideas/blob/main/ideas/30-hop-along.md). The game will be built inside the Potluck repository as a sibling binary; this repository is for the game's own docs, content and releases.

Status: idea. Working title chosen 2026-12-09 (earlier: Hop Along).

## Layout

| Path | What |
|---|---|
| `crates/sim` | `sunstill-sim`: the deterministic fixed-point sim and input-only rollback (M0), see [docs/m0.md](docs/m0.md) |
| `crates/script` | `sunstill-script`: Luau creations in a deterministic sandbox, with a step budget |

## Playing it (first window)

`cargo run` from the repo root (a Vulkan card; CI skips the game). P1: A/D, W jump, S grab. P2: arrows, Right Shift jump, Right Ctrl grab. Boxes for now; Potluck's rig and animations come next.

The game borrows Potluck's player looks and animation through a path dependency, so keep a Potluck checkout next to this one (`../potluck`). Nothing is changed or pushed there.

## Online (direct connection for now)

`cargo run -- host` prints a line for your friend: `cargo run -- join KEY ADDR`. It goes over iroh QUIC (datagrams for inputs, a stream for resync snapshots), directly on the same network. Each player uses the P1 keys. Relay and introductions through the Potluck market come later.
