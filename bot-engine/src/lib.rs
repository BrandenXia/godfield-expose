//! Browser adapter for the vendored gfcore. Never sends game commands.
use gfcore::{
    cards::{curse, Catalog},
    game::{Cmd, Game, HandCard, Player, Pool, QAtk},
    policy,
    search::{Config, Search},
};
use serde_json::{json, Value};
use std::{cell::RefCell, sync::Arc};

struct Engine {
    cat: Arc<Catalog>,
    pool: Arc<Pool>,
}
thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn number(v: &Value, key: &str, min: i64, max: i64) -> Result<i64, String> {
    v[key]
        .as_i64()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("Missing or invalid {key}"))
}

fn position(engine: &Engine, state: &Value) -> Result<Game, String> {
    let list = state["players"].as_array().ok_or("Missing players")?;
    if !(2..=9).contains(&list.len()) {
        return Err("Need 2–9 players".into());
    }
    let mut players = Vec::new();
    for v in list {
        let mut p = Player::new(number(v, "id", 1, i32::MAX as i64)?);
        if players.iter().any(|x: &Player| x.id == p.id) {
            return Err("Duplicate player ID".into());
        }
        p.hp = number(v, "hp", 0, 99)? as i32;
        p.mp = number(v, "mp", 0, 99)? as i32;
        p.cp = number(v, "cp", 0, 99)? as i32;
        p.team = number(v, "team", 0, 4)?;
        p.dead = v["dead"].as_bool().ok_or("Missing dead flag")?;
        p.confused = number(v, "confusionCount", 0, 9)? as u8;
        for c in v["curses"].as_array().ok_or("Missing curses")? {
            p.curses |= curse::parse(c.as_str().ok_or("Invalid curse")?);
        }
        if let Some(name) = v["guardian"].as_str() {
            p.guardian = engine
                .cat
                .guardian_kind(name)
                .ok_or("Unrecognized guardian")?;
        }
        if v["itemsAvailable"] != true || v["itemsTruncated"] == true {
            return Err("Full inventories are not available".into());
        }
        let cards = v["items"].as_array().ok_or("Missing items")?;
        if cards.len() > 64 {
            return Err("Inventory is too large".into());
        }
        for c in cards {
            let id = number(c, "id", 0, i32::MAX as i64 - 128)? as i32;
            let model = number(c, "modelId", 0, engine.cat.len() as i64 - 1)? as u16;
            if id == 0 && model == 0 {
                p.debt += 1;
                continue;
            }
            if id == 0 || model == 0 {
                return Err("A real item ID is concealed".into());
            }
            if p.cards.iter().any(|x| x.id == id) {
                return Err("Duplicate item ID".into());
            }
            // Exact received identities, including Dream cards. No disguise sampling.
            p.cards.push(HandCard {
                id,
                model,
                used: c["used"] == true,
                dream: false,
            });
        }
        p.next_id = p.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        players.push(p);
    }
    players.sort_by_key(|p| p.id);
    let d = &state["decision"];
    if d["complete"] != true {
        return Err("Decision state is incomplete".into());
    }
    let gf = number(d, "gf", 0, 1_000_000)? as i32;
    let tiebreak = if d["tiebreakGF"].is_null() {
        None
    } else {
        Some(number(d, "tiebreakGF", 0, 1_000_000)? as i32)
    };
    let mut g = Game::empty(
        engine.cat.clone(),
        engine.pool.clone(),
        players,
        1,
        tiebreak,
    );
    g.gf = gf;
    g.updates = number(state, "updateCount", 0, 1_000_000_000)?;
    g.turn = g
        .index_of(number(d, "attackTurnPlayerId", 1, i32::MAX as i64)?)
        .map_err(|e| format!("{e:?}"))?;
    let attacks = d["attacks"].as_array().ok_or("Missing attack queue")?;
    if attacks.len() > 64 {
        return Err("Attack queue is too large".into());
    }
    for (index, a) in attacks.iter().enumerate() {
        let from = g
            .index_of(number(a, "playerId", 1, i32::MAX as i64)?)
            .map_err(|e| format!("{e:?}"))?;
        let to = g
            .index_of(number(a, "targetPlayerId", 1, i32::MAX as i64)?)
            .map_err(|e| format!("{e:?}"))?;
        let ids = a["itemModelIds"]
            .as_array()
            .ok_or("Missing attack models")?;
        if ids.is_empty() || ids.len() > 64 {
            return Err("Invalid attack models".into());
        }
        let models = ids
            .iter()
            .map(|id| {
                id.as_u64()
                    .filter(|&n| n > 0 && n < engine.cat.len() as u64)
                    .map(|n| n as u16)
                    .ok_or("Unknown attack model")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let buy = number(a, "buyingItemModelId", 0, engine.cat.len() as i64 - 1)? as u16;
        let offer = (buy > 0).then_some((
            HandCard {
                id: g.players[to].next_id,
                model: buy,
                used: false,
                dream: false,
            },
            g.players[to].cards.len(),
        ));
        if buy > 0 {
            g.players[to].next_id += 1;
        }
        g.queue.push(QAtk {
            from,
            to,
            models,
            atk: number(a, "atk", 0, 100_000)? as i32,
            cp: number(a, "cp", 0, 100_000)? as i32,
            mp: number(a, "mp", 0, 100_000)? as i32,
            // Match the live bot adapter for the current defense. Later queued
            // attacks still need their hit rolls when the simulator reaches them.
            hit: if index == 0 {
                0
            } else {
                number(a, "hitRate", 0, 100)? as i32
            },
            offer,
            info: None,
        });
    }
    if !g.players[g.awaiting()].alive() {
        return Err("Waiting player is eliminated".into());
    }
    if g.queue.is_empty() && g.players[g.awaiting()].confused > 0 {
        return Err("Confusion: the server chooses this player's turn".into());
    }
    if g.queue.is_empty() && g.enemies(g.awaiting()).is_empty() {
        return Err("No living opponents remain".into());
    }
    Ok(g)
}

fn analyze(engine: &Engine, state: &Value) -> Result<Value, String> {
    let g = position(engine, state)?;
    let me = g.awaiting();
    let cfg = Config {
        oracle: 2,
        dream: false,
        threads: 1,
        worlds: 32,
        seed: g.updates as u64 ^ (g.players[me].id as u64 * 7919),
        ..Config::default()
    };
    let mut ranked = policy::ranked_with(&g, me, cfg.k, &cfg.params);
    // Keep the upstream team's focus-fire rule.
    let allied = g.living().any(|p| p != me && g.allied(me, p));
    let enemy = |c: &Cmd| match c {
        Cmd::Use {
            target: Some(t), ..
        } => g.index_of(*t).ok().filter(|&i| !g.allied(me, i)),
        _ => None,
    };
    if allied {
        if let Some(focus) = ranked.first().and_then(|r| enemy(&r.1)) {
            ranked.retain(|r| enemy(&r.1).is_none_or(|i| i == focus));
        }
    }
    if ranked.is_empty() {
        return Err("No supported move found".into());
    }
    let commands = ranked.iter().map(|r| r.1.clone()).collect::<Vec<_>>();
    let mut search = Search::new(cfg.clone());
    let values = search.evaluate(&g, me, &commands, cfg.worlds);
    let mean = |i: usize| {
        if values[i].1 == 0 {
            None
        } else {
            Some(values[i].0 / values[i].1 as f64)
        }
    };
    let best = (0..ranked.len())
        .max_by(|&a, &b| {
            mean(a)
                .unwrap_or(-1.0)
                .total_cmp(&mean(b).unwrap_or(-1.0))
                .then(b.cmp(&a))
        })
        .unwrap_or(0);
    let margin = if g.players[me].team == 0 && g.enemy_sides(me).len() > 1 {
        cfg.margin_ffa
    } else {
        cfg.margin
    };
    let chosen = if mean(0).is_some() && mean(best).unwrap_or(-1.0) - mean(0).unwrap() > margin {
        best
    } else {
        0
    };
    let candidates: Vec<Value> = ranked
        .iter()
        .enumerate()
        .map(|(i, r)| {
            json!({
                "command": r.1.to_json(), "kind": r.2, "heuristic": r.0,
                "value": mean(i), "samples": values[i].1, "recommended": i == chosen
            })
        })
        .collect();
    Ok(
        json!({"actorId": g.players[me].id, "phase": if g.buy_offer().is_some() { "buy" } else if g.pending().is_some() { "defense" } else { "turn" },
        "command": commands[chosen].to_json(), "chosen": chosen, "candidates": candidates,
        "method": if mean(0).is_none() { "heuristic" } else { "search" }, "worlds": cfg.worlds, "margin": margin,
        "information": "full", "hands": g.players.iter().map(|p| json!({"id":p.id,"models":p.cards.iter().map(|c|c.model).collect::<Vec<_>>(),"debt":p.debt})).collect::<Vec<_>>() }),
    )
}

fn call(v: Value) -> Result<Value, String> {
    if v["op"] == "init" {
        let cat = Arc::new(Catalog::from_json(&v["catalog"].to_string())?);
        if cat.len() != 297 {
            return Err("Unsupported catalog size".into());
        }
        let pool = Arc::new(Pool::new(&cat, cat.supported_pool()));
        ENGINE.with(|e| *e.borrow_mut() = Some(Engine { cat, pool }));
        return Ok(json!({"ready":true}));
    }
    ENGINE.with(|e| {
        analyze(
            e.borrow().as_ref().ok_or("Engine not initialized")?,
            &v["state"],
        )
    })
}

// A small JSON ABI keeps the build independent of wasm-bindgen and JS bundlers.
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8
}
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
}
#[no_mangle]
pub unsafe extern "C" fn run(ptr: *const u8, len: usize) -> usize {
    let result = serde_json::from_slice(std::slice::from_raw_parts(ptr, len))
        .map_err(|e| e.to_string())
        .and_then(call);
    let output = match result {
        Ok(v) => v,
        Err(e) => json!({"error": e}),
    };
    OUTPUT.with(|o| {
        let mut o = o.borrow_mut();
        *o = output.to_string().into_bytes();
        o.len()
    })
}
#[no_mangle]
pub extern "C" fn output_ptr() -> *const u8 {
    OUTPUT.with(|o| o.borrow().as_ptr())
}
