//! Learned policy (experimental): a small network that re-ranks the
//! heuristic's top candidates, trained to predict the search's value of each
//! candidate relative to the heuristic's first choice (`examples/policy_data`,
//! `tools/train_policy.py`).
//!
//! Fair play: every input is computed on `public_view` (other players'
//! hidden cards removed, as in a live request), never on the true hands.
use crate::cards::{Cat, Elem};
use crate::game::{Cmd, Game};
use crate::value;
use serde_json::Value;

pub const STATE_FEATURES: usize = value::FEATURES;
pub const HAND_TOKENS: usize = value::CARD_SLOTS;
pub const OPT_FEATURES: usize = 48;
pub const OPT_TOKENS: usize = 6;
/// Most candidates a training record or a net can hold. Each net knows how
/// many it was trained on (`PolicyNet::cands`; 10 for nets before 2026-12-24).
pub const MAX_CANDS: usize = 24;
/// Multiplayer training layouts: team per seat (0 = teamless), repeated by how common the layout is.
pub const LAYOUTS: [&[i64]; 12] = [
    &[0, 0, 0],
    &[0, 0, 0, 0],
    &[0, 0, 0, 0, 0],
    &[1, 2, 1, 2],
    &[1, 2, 1, 2],
    &[1, 2, 1, 2],
    &[1, 2, 3, 1, 2, 3],
    &[1, 2, 3, 1, 2, 3],
    &[1, 2, 3, 1, 2, 3],
    &[1, 2, 1, 2, 1, 2],
    &[1, 2, 1, 2, 1],
    &[1, 2, 2],
];
/// The game as `me` may see it: other players keep only public cards
/// (performed miracles) and no pending refills, and only the attack being
/// resolved is known - exactly what a live request carries.
pub fn public_view(g: &Game, me: usize) -> Game {
    let mut v = g.clone();
    let cat = g.cat.clone();
    for (p, pl) in v.players.iter_mut().enumerate() {
        if p != me {
            pl.cards.retain(|c| c.used && cat.get(c.model).cat == Cat::Miracle);
            pl.debt = 0;
        }
    }
    v.queue.truncate(1);
    v
}

pub fn state_features(public: &Game, me: usize) -> ([f32; STATE_FEATURES], [u16; HAND_TOKENS]) {
    (value::features(public, me), value::card_lists(public, me)[0])
}

fn curse_count(c: crate::cards::Curses) -> f32 {
    c.count_ones() as f32
}

/// Features of candidate `i` of `ranked` (the heuristic's list, best first),
/// from the public view.
pub fn option_features(public: &Game, me: usize, ranked: &[(f64, Cmd, &'static str)], i: usize) -> ([f32; OPT_FEATURES], [u16; OPT_TOKENS]) {
    let mut f = [0f32; OPT_FEATURES];
    let mut tokens = [0u16; OPT_TOKENS];
    let (score, cmd, _) = &ranked[i];
    f[0] = ((score - ranked[0].0) / 10.0).clamp(-5.0, 5.0) as f32;
    f[1] = (score / 50.0).clamp(-5.0, 5.0) as f32;
    f[2 + i.min(9)] = 1.0;
    let turn = public.pending().is_none() && public.buy_offer().is_none();
    f[12] = turn as u8 as f32;
    f[13] = public.pending().is_some() as u8 as f32;
    f[14] = public.buy_offer().is_some() as u8 as f32;
    let p = &public.players[me];
    let model_of = |id: i32| if id == 0 { Some(public.virtual_trade()) } else { p.cards.iter().find(|c| c.id == id).map(|c| c.model) };
    match cmd {
        Cmd::Use { ids, exchange, .. } => {
            f[15] = ids.is_empty() as u8 as f32;
            for (k, &id) in ids.iter().take(OPT_TOKENS).enumerate() {
                tokens[k] = model_of(id).unwrap_or(0);
            }
            if let Some(m) = ids.first().and_then(|&id| model_of(id)) {
                let c = public.cat.get(m).cat;
                let slot = match c {
                    Cat::Weapon => 0,
                    Cat::Armor => 1,
                    Cat::Sundry => 2,
                    Cat::Miracle => 3,
                    Cat::Trade => 4,
                    _ => 5,
                };
                f[16 + slot] = 1.0;
            }
            f[22] = ids.len() as f32 / 4.0;
            if let Some((hp, mp)) = exchange {
                f[44] = *hp as f32 / (*hp + *mp).max(1) as f32;
            }
        }
        Cmd::Bought(b) => f[15] = (!b) as u8 as f32,
    }
    // Afterstate on the public view (our hand is real; others have no
    // hidden cards there, so nothing hidden can leak).
    let mut after = public.clone();
    // Never the game's own RNG: that would reveal the real upcoming dice.
    after.rng = crate::rng::Rng::seeded(0x5eed ^ public.updates as u64);
    // Purchases have no afterstate: the seller's card is hidden in simulated
    // public views, so the nets were trained with these features at zero.
    if public.buy_offer().is_none() && after.step(me, cmd).is_ok() {
        f[24] = 1.0;
        let q = &after.players[me];
        f[25] = (q.hp - p.hp) as f32 / 20.0;
        f[26] = (q.mp - p.mp) as f32 / 20.0;
        f[27] = (q.cp - p.cp) as f32 / 20.0;
        let hidden = |pl: &crate::game::Player| pl.cards.iter().filter(|c| !c.used).count() as f32;
        f[28] = (hidden(q) - hidden(p)) / 5.0;
        f[29] = curse_count(q.curses) - curse_count(p.curses);
        let enemies = public.enemies(me);
        f[45] = enemies.iter().map(|&e| after.players[e].hp - public.players[e].hp).sum::<i32>() as f32 / 20.0;
        f[46] = enemies.iter().map(|&e| curse_count(after.players[e].curses) - curse_count(public.players[e].curses)).sum::<f32>();
        if let Some(a) = after.pending().filter(|a| a.source == me) {
            let to = after.awaiting();
            f[30] = 1.0;
            f[31] = a.power as f32 / 20.0;
            let e = match a.elem {
                Elem::None => 0,
                Elem::Fire => 1,
                Elem::Water => 2,
                Elem::Wood => 3,
                Elem::Stone => 4,
                Elem::Light => 5,
                Elem::Dark => 6,
            };
            f[32 + e] = 1.0;
            f[39] = a.damaging as u8 as f32;
            let hit = a.models.first().map_or(0, |&m| public.cat.get(m).hit);
            f[40] = if hit == 0 { 1.0 } else { hit as f32 / 100.0 };
            f[41] = after.players[to].hp as f32 / 40.0;
            let weakest = enemies.iter().copied().min_by_key(|&e| public.players[e].hp);
            f[42] = (Some(to) == weakest) as u8 as f32;
            f[43] = (to == me) as u8 as f32;
            f[47] = after.players[to].curses as f32 / 255.0;
        }
    }
    (f, tokens)
}

/// The re-ranking network exported by `tools/train_policy.py`.
pub struct PolicyNet {
    dim: usize,
    emb: Vec<f32>,
    s_mean: Vec<f32>,
    s_scale: Vec<f32>,
    o_mean: Vec<f32>,
    o_scale: Vec<f32>,
    /// (weights row-major out x in, bias) per layer.
    state_layers: Vec<(Vec<f32>, Vec<f32>, usize)>,
    opt_layers: Vec<(Vec<f32>, Vec<f32>, usize)>,
    pub margin: f64,
    /// Heuristic candidates considered (JSON `cands`).
    pub cands: usize,
}

impl std::fmt::Debug for PolicyNet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PolicyNet(dim {}, margin {})", self.dim, self.margin)
    }
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().map_or(vec![], |a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
}

fn layers(v: &Value) -> Vec<(Vec<f32>, Vec<f32>, usize)> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|l| {
            let w = floats(&l["w"]);
            let b = floats(&l["b"]);
            let cols = w.len() / b.len().max(1);
            (w, b, cols)
        })
        .collect()
}

/// Dot product with 8 independent accumulators (vectorizes).
#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mut acc = [0f32; 8];
    let mut ca = a.chunks_exact(8);
    let mut cb = b.chunks_exact(8);
    for (x, y) in (&mut ca).zip(&mut cb) {
        for k in 0..8 {
            acc[k] += x[k] * y[k];
        }
    }
    let tail: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    acc.iter().sum::<f32>() + tail
}

fn dense(x: &[f32], (w, b, cols): &(Vec<f32>, Vec<f32>, usize), relu: bool) -> Vec<f32> {
    b.iter()
        .enumerate()
        .map(|(r, &bias)| {
            let s = bias + dot(&w[r * cols..(r + 1) * cols], x);
            if relu {
                s.max(0.0)
            } else {
                s
            }
        })
        .collect()
}

/// The bundled policy for this game: `policy_duel_wide.json` when it started
/// as 1v1, else `policy_multi_wide2.json` (same rule as `value::bundled_for`).
pub fn bundled_for(g: &Game) -> &'static PolicyNet {
    static DUEL: std::sync::OnceLock<PolicyNet> = std::sync::OnceLock::new();
    static MULTI: std::sync::OnceLock<PolicyNet> = std::sync::OnceLock::new();
    if g.players.len() == 2 {
        DUEL.get_or_init(|| PolicyNet::from_json(include_str!("../data/policy_duel_wide.json")).expect("bundled duel policy"))
    } else {
        MULTI.get_or_init(|| PolicyNet::from_json(include_str!("../data/policy_multi_wide2.json")).expect("bundled policy"))
    }
}

impl PolicyNet {
    /// The heuristic's top candidates re-ranked: the best predicted gain if
    /// it exceeds the margin, else the heuristic's own choice.
    pub fn choose(&self, g: &Game, me: usize) -> Cmd {
        let ranked = crate::policy::ranked(g, me, self.cands);
        if ranked.len() <= 1 {
            return ranked.into_iter().next().map_or_else(Cmd::pass, |r| r.1);
        }
        let gains = self.gains(g, me, &ranked);
        let best = (0..gains.len()).max_by(|&a, &b| gains[a].total_cmp(&gains[b])).unwrap_or(0);
        ranked[if gains[best] > self.margin { best } else { 0 }].1.clone()
    }
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let dim = v["dim"].as_u64().unwrap_or(0) as usize;
        Ok(Self {
            dim,
            emb: floats(&v["emb"]),
            s_mean: floats(&v["s_mean"]),
            s_scale: floats(&v["s_scale"]),
            o_mean: floats(&v["o_mean"]),
            o_scale: floats(&v["o_scale"]),
            state_layers: layers(&v["state"]),
            opt_layers: layers(&v["opt"]),
            margin: v["margin"].as_f64().unwrap_or(0.0),
            cands: v["cands"].as_u64().map_or(10, |c| (c as usize).min(MAX_CANDS)),
        })
    }
    fn embed(&self, tokens: &[u16]) -> Vec<f32> {
        let mut s = vec![0f32; self.dim];
        for &t in tokens.iter().filter(|&&t| t != 0 && (t as usize) < 1024) {
            for (a, b) in s.iter_mut().zip(&self.emb[t as usize * self.dim..(t as usize + 1) * self.dim]) {
                *a += b;
            }
        }
        s
    }
    /// Predicted value gain of each candidate over the first (heuristic) one.
    pub fn gains(&self, g: &Game, me: usize, ranked: &[(f64, Cmd, &'static str)]) -> Vec<f64> {
        let public = public_view(g, me);
        let (sf, hand) = state_features(&public, me);
        let mut x: Vec<f32> = sf.iter().zip(&self.s_mean).zip(&self.s_scale).map(|((v, m), s)| (v - m) * s).collect();
        x.extend(self.embed(&hand));
        let mut h = x;
        for l in &self.state_layers {
            h = dense(&h, l, true);
        }
        // The state's share of the first option layer is the same for every
        // candidate: compute it once (columns OPT_FEATURES + dim onward).
        let (w1, b1, cols) = &self.opt_layers[0];
        let head = OPT_FEATURES + self.dim;
        let base: Vec<f32> = b1.iter().enumerate().map(|(r, &b)| b + dot(&w1[r * cols + head..(r + 1) * cols], &h)).collect();
        let n = self.opt_layers.len();
        let scores: Vec<f64> = (0..ranked.len().min(self.cands))
            .map(|i| {
                let (of, tok) = option_features(&public, me, ranked, i);
                let mut y: Vec<f32> = of.iter().zip(&self.o_mean).zip(&self.o_scale).map(|((v, m), s)| (v - m) * s).collect();
                y.extend(self.embed(&tok));
                let mut z: Vec<f32> = base
                    .iter()
                    .enumerate()
                    .map(|(r, &b)| {
                        let s = b + dot(&w1[r * cols..r * cols + head], &y);
                        if n > 1 {
                            s.max(0.0)
                        } else {
                            s
                        }
                    })
                    .collect();
                for (k, l) in self.opt_layers.iter().enumerate().skip(1) {
                    z = dense(&z, l, k + 1 < n);
                }
                z[0] as f64
            })
            .collect();
        scores.iter().map(|s| s - scores[0]).collect()
    }
}
