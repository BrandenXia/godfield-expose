//! JSON wire formats: server commands, and the public decision request used
//! by the live client (same schema as the legacy native `Request`).
use crate::game::Cmd;
use serde_json::{json, Value};

impl Cmd {
    pub fn from_json(v: &Value) -> Result<Self, String> {
        if let Some(b) = v.get("bought") {
            return b.as_bool().map(Cmd::Bought).ok_or_else(|| "bought must be a boolean".into());
        }
        let ids = match v.get("itemIds") {
            Some(a) => a.as_array().ok_or("itemIds must be an array")?.iter().map(|x| x.as_i64().unwrap_or(-1) as i32).collect(),
            None => vec![],
        };
        let target = v.get("targetPlayerId").and_then(Value::as_i64);
        let exchange = match (v.get("mp").and_then(Value::as_i64), v.get("cp").and_then(Value::as_i64)) {
            (Some(m), Some(c)) => Some((m as i32, c as i32)),
            (None, None) => None,
            _ => return Err("exchange needs both mp and cp".into()),
        };
        Ok(Cmd::Use { ids, target, exchange })
    }
    pub fn to_json(&self) -> Value {
        match self {
            Cmd::Bought(b) => json!({ "bought": b }),
            Cmd::Use { ids, target, exchange } => {
                let mut v = json!({});
                if !ids.is_empty() {
                    v["itemIds"] = json!(ids);
                }
                if let Some(t) = target {
                    v["targetPlayerId"] = json!(t);
                }
                if let Some((m, c)) = exchange {
                    v["mp"] = json!(m);
                    v["cp"] = json!(c);
                }
                v
            }
        }
    }
}

use crate::cards::{curse, Cat, Catalog, Elem};
use crate::game::{Game, HandCard, Player, Pool, QAtk};
use crate::select::AtkInfo;
use std::sync::Arc;

fn cat_name(c: Cat) -> &'static str {
    match c {
        Cat::Trade => "trade",
        Cat::Weapon => "weapons",
        Cat::Armor => "armor",
        Cat::Sundry => "sundries",
        Cat::Miracle => "miracles",
        Cat::Devil => "devils",
        Cat::Guardian => "guardians",
        Cat::Phenomenon => "phenomena",
        Cat::None => "",
    }
}
fn parse_cat(s: &str) -> Cat {
    match s {
        "trade" => Cat::Trade,
        "weapons" => Cat::Weapon,
        "armor" => Cat::Armor,
        "sundries" => Cat::Sundry,
        "miracles" => Cat::Miracle,
        _ => Cat::None,
    }
}
fn parse_elem(s: &str) -> Elem {
    [Elem::Fire, Elem::Water, Elem::Wood, Elem::Stone, Elem::Light, Elem::Dark].into_iter().find(|e| e.name() == s).unwrap_or(Elem::None)
}

/// The public decision request for `p` (legacy native `Request` schema):
/// own hand, and only performed miracles of enemies.
pub fn request(g: &Game, p: usize) -> Value {
    let player = |i: usize, own: bool| {
        let pl = &g.players[i];
        let cards: Vec<Value> = pl
            .cards
            .iter()
            .filter(|c| own || (c.used && g.card(c.model).cat == Cat::Miracle))
            .map(|c| json!({"id": c.id, "model_id": c.model, "used": c.used, "dream": own && c.dream}))
            .collect();
        // Own pending refills (live: empty {id: 0} slots in our items).
        let debt = if own { pl.debt } else { 0 };
        json!({"id": pl.id, "hp": pl.hp, "mp": pl.mp, "cp": pl.cp, "curses": curse::names(pl.curses),
               "guardian": g.cat.guardians.get((pl.guardian as usize).wrapping_sub(1)), "team": pl.team, "cards": cards, "debt": debt,
               "dead": pl.dead, "confused": pl.confused})
    };
    let attack = g.pending().map(|a| {
        json!({"source": g.players[a.source].id, "power": a.power, "damaging": a.damaging, "category": cat_name(a.cat),
               "element": a.elem.name(), "cp": a.cp, "models": a.models})
    });
    let allies: Vec<Value> = g.living().filter(|&i| i != p && g.allied(p, i)).map(|i| player(i, false)).collect();
    // A dead player's pending attack (Ascension Bow) still needs its source.
    let mut enemies: Vec<usize> = g.enemies(p);
    if let Some(a) = g.pending() {
        if a.source != p && g.players[a.source].dead && !enemies.contains(&a.source) {
            enemies.push(a.source);
        }
    }
    json!({"me": player(p, true), "enemies": enemies.into_iter().map(|i| player(i, false)).collect::<Vec<_>>(),
           "allies": allies,
           "attack": attack, "virtual_trade": g.virtual_trade(), "buy": g.buy_offer(),
           "player_count": g.players.len(), "attack_queue_count": g.queue.len(), "gf": g.gf, "updates": g.updates,
           "tiebreak": g.tiebreak, "turn": g.players[g.turn].id, "guarded": g.guarded})
}

/// Rebuild a decision state from a public request (live play). Other hands
/// hold only their public performed miracles. Players are ordered by id (seat
/// order, so turns rotate as in the real game); returns the acting index.
pub fn from_request(cat: Arc<Catalog>, pool: Arc<Pool>, r: &Value) -> Result<(Game, usize), String> {
    let decode = |v: &Value| -> Result<Player, String> {
        let mut p = Player::new(v["id"].as_i64().ok_or("player id")?);
        p.team = v["team"].as_i64().unwrap_or(0);
        p.hp = v["hp"].as_i64().unwrap_or(0) as i32;
        p.mp = v["mp"].as_i64().unwrap_or(0) as i32;
        p.cp = v["cp"].as_i64().unwrap_or(0) as i32;
        // Guardian by planet name; a bare `true` (unknown kind) cannot act.
        p.guardian = match &v["guardian"] {
            Value::String(name) => cat.guardian_kind(name).unwrap_or(u8::MAX),
            Value::Bool(true) => u8::MAX,
            _ => 0,
        };
        for c in v["curses"].as_array().into_iter().flatten() {
            p.curses |= curse::parse(c.as_str().unwrap_or(""));
        }
        p.confused = v["confused"].as_u64().unwrap_or(0).min(9) as u8;
        for c in v["cards"].as_array().into_iter().flatten() {
            let model = c["model_id"].as_u64().unwrap_or(0) as u16;
            p.cards.push(HandCard { id: c["id"].as_i64().unwrap_or(0) as i32, model, used: c["used"].as_bool().unwrap_or(false), dream: c["dream"].as_bool().unwrap_or(false) });
        }
        p.debt = v["debt"].as_u64().unwrap_or(0) as usize;
        p.dead = v["dead"].as_bool().unwrap_or(false);
        p.next_id = p.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        Ok(p)
    };
    let mut players = vec![decode(&r["me"])?];
    for e in r["allies"].as_array().into_iter().flatten().chain(r["enemies"].as_array().into_iter().flatten()) {
        players.push(decode(e)?);
    }
    if players.len() < 2 {
        return Err("request needs at least one other player".into());
    }
    let my_id = players[0].id;
    players.sort_by_key(|p| p.id);
    let me = players.iter().position(|p| p.id == my_id).unwrap();
    let index = |id: Option<i64>, default: usize, players: &[Player]| id.and_then(|id| players.iter().position(|p| p.id == id)).unwrap_or(default);
    let apocalypse = r["virtual_trade"].as_u64() == Some(2);
    let gf = r["gf"].as_i64().unwrap_or(20) as i32;
    let enemy = (0..players.len()).find(|&i| i != me && (players[me].team == 0 || players[i].team != players[me].team)).unwrap_or((me + 1) % players.len());
    // The room's tiebreak GF is public; older requests only flag Apocalypse.
    let tiebreak = r["tiebreak"].as_i64().map(|t| t as i32).or(apocalypse.then_some(gf));
    let mut g = Game::empty(cat.clone(), pool, players, 0, tiebreak);
    g.gf = gf;
    g.updates = r["updates"].as_i64().unwrap_or(1);
    g.turn = me;
    if let Some(model) = r["buy"].as_u64().filter(|&m| m > 0) {
        g.players[me].debt = 1;
        g.queue.push(QAtk { from: me, to: enemy, models: vec![5], atk: 0, cp: 0, mp: 0, hit: 0, offer: Some((HandCard { id: -1, model: model as u16, used: false, dream: false }, 0)), info: None });
    } else if let Some(a) = r["attack"].as_object() {
        let source_id = a.get("source").and_then(Value::as_i64);
        let source = index(source_id, enemy, &g.players);
        let models: Vec<u16> = a.get("models").and_then(Value::as_array).into_iter().flatten().filter_map(|m| m.as_u64()).map(|m| m as u16).collect();
        let info = AtkInfo {
            source,
            power: a.get("power").and_then(Value::as_i64).unwrap_or(0) as i32,
            damaging: a.get("damaging").and_then(Value::as_bool).unwrap_or(false),
            cat: parse_cat(a.get("category").and_then(Value::as_str).unwrap_or("")),
            elem: parse_elem(a.get("element").and_then(Value::as_str).unwrap_or("")),
            cp: a.get("cp").and_then(Value::as_i64).unwrap_or(0) as i32,
            models: models.clone(),
        };
        g.turn = source;
        g.queue.push(QAtk { from: source, to: me, models, atk: 0, cp: info.cp, mp: 0, hit: 0, offer: None, info: Some(info) });
    }
    // Whose turn it is and whether guardians already acted after it (both
    // public): a reflected or guardian attack does not come from the turn's
    // player. Older requests lack them and keep the guess above.
    g.turn = index(r["turn"].as_i64(), g.turn, &g.players);
    g.guarded = r["guarded"].as_bool().unwrap_or(false);
    Ok((g, me))
}

/// Server-style room document for `g` (used to test the live client path).
pub fn room_doc(g: &Game) -> Value {
    let players: Vec<Value> = g
        .players
        .iter()
        .map(|p| {
            let items: Vec<Value> = p.cards.iter().map(|c| json!({"id": c.id, "modelId": c.model, "used": c.used})).collect();
            let mut v = json!({"id": p.id, "userId": format!("local-{}", p.id), "name": format!("P{}", p.id), "hp": p.hp, "mp": p.mp,
                   "cp": p.cp, "curses": curse::names(p.curses), "items": items, "dead": p.dead, "team": p.team});
            // Guardians by planet name, as the server sends them.
            if let Some(name) = g.cat.guardians.get((p.guardian as usize).wrapping_sub(1)) {
                v["guardian"] = json!(name);
            }
            if p.confused > 0 {
                v["confusionCount"] = json!(p.confused);
            }
            v
        })
        .collect();
    let attacks: Vec<Value> = g
        .queue
        .iter()
        .map(|a| {
            let mut v = json!({"playerId": g.players[a.from].id, "targetPlayerId": g.players[a.to].id, "itemModelIds": a.models});
            if a.atk > 0 {
                v["atk"] = json!(a.atk);
            }
            if a.cp > 0 {
                v["cp"] = json!(a.cp);
            }
            if let Some((c, _)) = a.offer {
                v["buyingItemModelId"] = json!(c.model);
            }
            v
        })
        .collect();
    json!({"game": {"players": players, "attacks": attacks, "attackTurnPlayerId": g.players[g.turn].id, "gf": g.gf,
                    "tiebreakGF": g.tiebreak, "updateCount": g.updates, "isOver": g.over, "events": []}})
}

/// Replay one legacy trace row (seed, players, tiebreak, ordered commands,
/// final state) and return the differences from its recorded final state.
pub fn replay_trace(cat: &Arc<Catalog>, pool: &Arc<Pool>, r: &Value) -> Vec<String> {
    let tb = r["tiebreak"].as_i64().map(|t| t as i32);
    let mut g = match Game::new(cat.clone(), pool.clone(), r["n"].as_u64().unwrap_or(2) as usize, r["seed"].as_u64().unwrap_or(0), tb) {
        Ok(g) => g,
        Err(e) => return vec![format!("new: {e:?}")],
    };
    let mut diffs = vec![];
    for c in r["commands"].as_array().into_iter().flatten() {
        let actor = g.index_of(c[0].as_i64().unwrap_or(0));
        let cmd = Cmd::from_json(&c[1]);
        match (actor, cmd) {
            (Ok(a), Ok(cmd)) => {
                if let Err(e) = g.step(a, &cmd) {
                    diffs.push(format!("step error {e:?}"));
                    break;
                }
            }
            _ => {
                diffs.push("bad command row".into());
                break;
            }
        }
    }
    let f = &r["final"];
    if g.gf as i64 != f["gf"].as_i64().unwrap_or(-1) || g.over != f["over"].as_bool().unwrap_or(false) {
        diffs.push(format!("gf/over {} {} vs {} {}", g.gf, g.over, f["gf"], f["over"]));
    }
    for (p, fp) in g.players.iter().zip(f["players"].as_array().into_iter().flatten()) {
        let items: Vec<Value> = p.cards.iter().map(|c| json!([c.id, c.model, c.used])).collect();
        let mut curses = curse::names(p.curses);
        curses.sort();
        let same = json!([p.hp, p.mp, p.cp, p.dead, curses, items]) == json!([fp["hp"], fp["mp"], fp["cp"], fp["dead"], fp["curses"], fp["items"]]);
        if !same {
            diffs.push(format!("player {} differs", p.id));
        }
    }
    diffs
}
