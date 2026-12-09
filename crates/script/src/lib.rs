//! Luau creations for the deterministic sim.
//!
//! Luau numbers are doubles. Doubles add, subtract, multiply, divide and compare
//! exactly the same on every machine (IEEE 754), but `math.sin` and friends call
//! the platform's libm, `pairs` orders hashed keys by address, and the clock and
//! random numbers are never the same twice. So the sandbox gives a script only:
//! arithmetic, `math.floor/ceil/abs/min/max/clamp`, `bit32`, `string` and `table`
//! minus `pairs`/`next`, and the sim's own numbers passed in as arguments.
//! A run is limited by a count of VM interrupts, which is the same on every machine,
//! and never by wall-clock time.

use mlua::prelude::LuaCompiler as Compiler;
use mlua::{Function, Lua, Value, VmState};
use std::sync::Arc;
use sunstill_sim::{Behavior, Decision};

/// VM interrupts allowed for one call. Luau interrupts at function calls and loop
/// back-edges, so this bounds work without a clock.
pub const BUDGET: u32 = 20_000;

pub struct Script {
    lua: Lua,
    decide: Function,
    used: Arc<std::sync::atomic::AtomicU32>,
}

#[derive(Debug)]
pub enum ScriptError {
    Load(String),
    Run(String),
}

fn sandbox(lua: &Lua) -> mlua::Result<()> {
    let g = lua.globals();
    // keep only what is pure; build a new math table
    let math: mlua::Table = g.get("math")?;
    let safe = lua.create_table()?;
    for name in ["floor", "ceil", "abs", "min", "max", "clamp", "sign", "huge"] {
        let v: Value = math.get(name)?;
        safe.set(name, v)?;
    }
    g.set("math", safe)?;
    for name in [
        "os", "io", "debug", "coroutine", "utf8", "vector", "buffer", "require", "pairs", "next", "print", "tostring", "tonumber",
        "collectgarbage", "gcinfo", "newproxy", "getfenv", "setfenv", "loadstring", "load", "dofile", "rawequal", "rawget", "rawset",
        "rawlen", "getmetatable", "setmetatable", "typeof", "unpack", "xpcall", "pcall",
    ] {
        g.set(name, Value::Nil)?;
    }
    let table: mlua::Table = g.get("table")?;
    table.set("sort", Value::Nil)?; // a comparator can be inconsistent; sorting is left to the host
    lua.sandbox(true)
}

impl Script {
    pub fn load(source: &str) -> Result<Script, ScriptError> {
        let lua = Lua::new();
        // Optimization level 0: the compiler must not turn `math.sin(x)` and friends into
        // direct calls to the built-in functions, which would sidestep the sandboxed `math`.
        lua.set_compiler(Compiler::new().set_optimization_level(0));
        sandbox(&lua).map_err(|e| ScriptError::Load(e.to_string()))?;
        let used = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counter = used.clone();
        lua.set_interrupt(move |_| {
            let n = counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if n > BUDGET {
                Err(mlua::Error::runtime("the script used up its steps"))
            } else {
                Ok(VmState::Continue)
            }
        });
        lua.load(source).set_name("creation").exec().map_err(|e| ScriptError::Load(e.to_string()))?;
        let decide: Function = lua.globals().get("decide").map_err(|e| ScriptError::Load(e.to_string()))?;
        Ok(Script { lua, decide, used })
    }

    pub fn globals_exist(&self, name: &str) -> bool {
        !matches!(self.lua.globals().get::<Value>(name), Ok(Value::Nil) | Err(_))
    }

    pub fn try_decide(&self, d: Decision) -> Result<(i32, u32), ScriptError> {
        self.used.store(0, std::sync::atomic::Ordering::Relaxed);
        let (vx, pause): (f64, f64) = self
            .decide
            .call((d.vx as f64, d.pause as f64, d.hit_wall, d.at_edge, d.roll as f64))
            .map_err(|e| ScriptError::Run(e.to_string()))?;
        // the sim takes whole numbers only
        if vx.fract() != 0.0 || pause.fract() != 0.0 || !vx.is_finite() || !pause.is_finite() {
            return Err(ScriptError::Run("a script returned a number that is not whole".into()));
        }
        Ok((vx as i32, pause.clamp(0.0, 255.0) as u32))
    }
}

impl Behavior for Script {
    /// A script that fails leaves the creature as it was: every machine fails the
    /// same way at the same step, so peers still agree.
    fn decide(&self, d: Decision) -> (i32, u32) {
        self.try_decide(d).unwrap_or((d.vx, d.pause))
    }
}
