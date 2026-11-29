//! Learned position value: P(win) for a player at a turn boundary, from a
//! small MLP over hand-crafted features. Inside search it is applied to
//! sampled (determinized) worlds, so it may read every hand in that world.
use crate::cards::{curse, Ab, Card, Cat, Elem};
use crate::game::{Game, Player};
use serde_json::Value;

pub const PLAYER_FEATURES: usize = 42;
pub const FEATURES: usize = 3 * PLAYER_FEATURES + 14;

fn player_features(g: &Game, p: &Player, out: &mut [f32]) {
    let mut f = [0f32; PLAYER_FEATURES];
    let hp = p.hp as f32;
    f[0] = hp.min(15.0) / 15.0;
    f[1] = (hp - 15.0).clamp(0.0, 15.0) / 15.0;
    f[2] = (hp - 30.0).max(0.0) / 30.0;
    f[3] = p.mp as f32 / 20.0;
    f[4] = p.cp as f32 / 20.0;
    for (i, c) in [curse::COLD, curse::FEVER, curse::HELL, curse::HEAVEN, curse::FLASH, curse::DARKCLOUD, curse::FOG | curse::DREAM].iter().enumerate() {
        f[5 + i] = p.has(*c) as u8 as f32;
    }
    let mut hidden = 0;
    for c in &p.cards {
        let m: &Card = g.card(c.model);
        let performed = c.used && m.cat == Cat::Miracle;
        if !performed {
            hidden += 1;
        }
        let affordable = m.cat != Cat::Miracle || m.cost <= p.mp;
        match m.cat {
            Cat::Weapon => {
                f[13] += 1.0;
                if m.plus {
                    f[16] += m.atk as f32 / 20.0;
                } else {
                    f[14] = f[14].max(m.atk as f32 / 10.0);
                    f[15] += m.atk as f32 / 20.0;
                }
                if m.elem == Elem::Dark {
                    f[17] += 1.0;
                }
                if m.elem == Elem::Light {
                    f[18] = f[18].max(m.atk as f32 / 10.0);
                }
                if m.hit > 0 {
                    f[19] += m.atk as f32 * m.hit as f32 / 1000.0;
                }
            }
            Cat::Armor => {
                f[20] += 1.0;
                f[21] += m.def as f32 / 20.0;
                f[22] = f[22].max(m.def as f32 / 10.0);
                match m.elem {
                    Elem::Light => f[23] += m.def as f32 / 10.0,
                    // Elemental armor defends the opposite element's attacks.
                    Elem::Fire => f[38] += m.def as f32 / 10.0,
                    Elem::Water => f[39] += m.def as f32 / 10.0,
                    Elem::Wood => f[40] += m.def as f32 / 10.0,
                    Elem::Stone => f[41] += m.def as f32 / 10.0,
                    _ => {}
                }
                if m.plus {
                    f[16] += m.atk as f32 / 20.0;
                }
            }
            _ => {}
        }
        match m.ab {
            Ab::BounceWeapon | Ab::ReflectWeapon | Ab::BlockWeapon if affordable => f[24] += 1.0,
            Ab::BounceMiracle | Ab::ReflectMiracle | Ab::BlockMiracle if affordable => f[25] += 1.0,
            Ab::ReflectAnything => f[26] += 1.0,
            Ab::FilterAtkElement => f[27] += 1.0,
            Ab::BoostHP => f[28] += m.value as f32 / 20.0,
            Ab::Revive => f[29] += 1.0,
            Ab::BoostMP | Ab::BoostMPAndAddCurse => f[30] += m.value as f32 / 20.0,
            Ab::RemoveAllCurses | Ab::RemoveMildCurses => f[31] += 1.0,
            Ab::Exchange => f[32] += 1.0,
            Ab::Sell | Ab::Buy => f[33] += 1.0,
            _ => {}
        }
        if m.cat == Cat::Miracle {
            if performed {
                f[34] += 1.0;
            }
            if m.atk > 0 && affordable {
                f[35] += 1.0;
                f[36] = f[36].max(m.atk as f32 / 10.0);
            }
            if m.elem == Elem::Dark && affordable {
                f[17] += 1.0;
            }
        }
        if m.elem == Elem::Light && m.cat != Cat::Armor && m.atk > 0 && affordable {
            f[18] = f[18].max(m.atk as f32 / 10.0);
        }
    }
    f[12] = hidden as f32 / 10.0;
    // (Slot 37 held pending refills, always 0 at the turn boundaries the net
    // scores; it now marks a guardian. Older models ignore constant slots.)
    f[37] = (p.guardian != 0) as u8 as f32;
    out.copy_from_slice(&f);
}

/// Card slots per player in `card_lists`.
pub const CARD_SLOTS: usize = 20;

/// The cards of `me`, its strongest living enemy and strongest living ally
/// (the players `features` describes) as tokens: model id for a held card,
/// model + 512 for a performed miracle, 0 for an empty slot.
pub fn card_lists(g: &Game, me: usize) -> [[u16; CARD_SLOTS]; 3] {
    let enemies = g.enemies(me);
    let allies: Vec<usize> = g.living().filter(|&p| p != me && g.allied(me, p)).collect();
    let strongest = |ps: &[usize]| ps.iter().copied().max_by_key(|&p| g.players[p].hp);
    let mut out = [[0u16; CARD_SLOTS]; 3];
    for (slot, who) in [Some(me), Some(strongest(&enemies).unwrap_or(me)), strongest(&allies)].into_iter().enumerate() {
        let Some(p) = who else { continue };
        for (i, c) in g.players[p].cards.iter().take(CARD_SLOTS).enumerate() {
            let performed = c.used && g.card(c.model).cat == Cat::Miracle;
            out[slot][i] = c.model + if performed { 512 } else { 0 };
        }
    }
    out
}

/// Features for `me`, its strongest living enemy and strongest living ally
/// (by HP; zeros without allies), plus turn, team and table aggregates and
/// the Apocalypse (devil) phase. New features go at the end: models trained
/// on a prefix of them still load (see `Mlp`).
pub fn features(g: &Game, me: usize) -> [f32; FEATURES] {
    let mut out = [0f32; FEATURES];
    let enemies = g.enemies(me);
    let allies: Vec<usize> = g.living().filter(|&p| p != me && g.allied(me, p)).collect();
    let strongest = |ps: &[usize]| ps.iter().copied().max_by_key(|&p| g.players[p].hp);
    let k = PLAYER_FEATURES;
    player_features(g, &g.players[me], &mut out[..k]);
    player_features(g, &g.players[strongest(&enemies).unwrap_or(me)], &mut out[k..2 * k]);
    if let Some(a) = strongest(&allies) {
        player_features(g, &g.players[a], &mut out[2 * k..3 * k]);
    }
    let k = 3 * k;
    let turn = g.awaiting();
    out[k] = (turn == me) as u8 as f32;
    out[k + 1] = g.gf as f32 / 50.0;
    out[k + 2] = enemies.len() as f32 - 1.0;
    out[k + 3] = enemies.iter().map(|&e| g.players[e].hp).sum::<i32>() as f32 / 100.0;
    out[k + 4] = allies.len() as f32;
    out[k + 5] = g.living().count() as f32 / 9.0;
    out[k + 6] = allies.iter().map(|&a| g.players[a].hp).sum::<i32>() as f32 / 100.0;
    out[k + 7] = (turn != me && g.allied(me, turn)) as u8 as f32;
    out[k + 8] = (g.virtual_trade() == crate::game::SACRIFICE) as u8 as f32;
    out[k + 9] = g.tiebreak.map_or(2.0, |t| ((t - g.gf).max(0) as f32 / 50.0).min(2.0));
    // Weakest living enemy / ally HP: focus fire shows up before a kill.
    out[k + 10] = enemies.iter().map(|&e| g.players[e].hp).min().unwrap_or(0) as f32 / 40.0;
    out[k + 11] = allies.iter().map(|&a| g.players[a].hp).min().unwrap_or(0) as f32 / 40.0;
    // Enemy sides (a team, or one teamless player each) and the largest one:
    // a lone player against a team of two is not a 3-player free-for-all
    // (wins 17% vs 34% in heuristic play).
    let sides = g.enemy_sides(me);
    out[k + 12] = sides.len() as f32 / 4.0;
    out[k + 13] = sides.iter().copied().max().unwrap_or(0) as f32 / 4.0;
    out
}

/// Perceptron with tanh hidden layers and a sigmoid output over the
/// normalized features, optionally followed by a sum of learned card
/// embeddings per described player (`card_lists`). Reads the original
/// one-hidden-layer format (`hidden`, `w1`, `b1`, `w2`, `b2`) and
/// `tools/train_cards.py`'s `deep` format. A model may use only the first
/// `n` features (trained before later ones were added).
pub struct Mlp {
    n: usize,
    mean: Vec<f32>,
    scale: Vec<f32>,
    dim: usize,    // card embedding width; 0 = no cards
    emb: Vec<f32>, // 1024 tokens x dim
    layers: Vec<Layer>,
}

struct Layer {
    rows: usize,
    cols: usize,
    w: Vec<f32>, // rows x cols
    b: Vec<f32>,
}

impl std::fmt::Debug for Mlp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sizes: Vec<usize> = self.layers.iter().map(|l| l.rows).collect();
        write!(f, "Mlp({sizes:?}, cards {})", self.dim)
    }
}

impl Mlp {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let vec = |x: &Value, k: &str| -> Result<Vec<f32>, String> {
            x[k].as_array().ok_or(format!("missing {k}"))?.iter().map(|x| x.as_f64().map(|f| f as f32).ok_or(format!("bad {k}"))).collect()
        };
        let mean = vec(&v, "mean")?;
        // A feature that never varied in training carries no information; its
        // normalization scale (1 / tiny std) would turn any live value into
        // garbage, so ignore it.
        let scale: Vec<f32> = vec(&v, "scale")?.into_iter().map(|x| if x > 100.0 { 0.0 } else { x }).collect();
        let n = mean.len();
        let (dim, emb, layers) = if v.get("layers").is_some() {
            let dim = v["dim"].as_u64().unwrap_or(0) as usize;
            if dim > 0 && v["slots"].as_u64() != Some(CARD_SLOTS as u64) {
                return Err("value model card slots do not match CARD_SLOTS".into());
            }
            let mut layers = Vec::new();
            for l in v["layers"].as_array().ok_or("bad layers")? {
                let rows = l["rows"].as_u64().ok_or("missing rows")? as usize;
                let cols = l["cols"].as_u64().ok_or("missing cols")? as usize;
                layers.push(Layer { rows, cols, w: vec(l, "w")?, b: vec(l, "b")? });
            }
            (dim, vec(&v, "emb")?, layers)
        } else {
            let hidden = v["hidden"].as_u64().ok_or("missing hidden")? as usize;
            let b2 = v["b2"].as_f64().ok_or("missing b2")? as f32;
            let first = Layer { rows: hidden, cols: n, w: vec(&v, "w1")?, b: vec(&v, "b1")? };
            (0, Vec::new(), vec![first, Layer { rows: 1, cols: hidden, w: vec(&v, "w2")?, b: vec![b2] }])
        };
        let m = Self { n, mean, scale, dim, emb, layers };
        let mut width = n + 3 * dim;
        for l in &m.layers {
            if l.cols != width || l.w.len() != l.rows * l.cols || l.b.len() != l.rows {
                return Err("value model layer shapes are inconsistent".into());
            }
            width = l.rows;
        }
        if n > FEATURES || m.scale.len() != n || width != 1 || m.emb.len() != 1024 * dim {
            return Err("value model shape does not match FEATURES".into());
        }
        Ok(m)
    }

    /// P(win) for `me` in `g`.
    pub fn eval_game(&self, g: &Game, me: usize) -> f64 {
        let x = features(g, me);
        let mut z: Vec<f32> = (0..self.n).map(|i| (x[i] - self.mean[i]) * self.scale[i]).collect();
        if self.dim > 0 {
            for list in card_lists(g, me) {
                let mut sum = vec![0f32; self.dim];
                for &t in list.iter().filter(|&&t| t != 0 && (t as usize) < 1024) {
                    for (s, e) in sum.iter_mut().zip(&self.emb[t as usize * self.dim..(t as usize + 1) * self.dim]) {
                        *s += e;
                    }
                }
                z.extend(sum);
            }
        }
        let last = self.layers.len() - 1;
        for (i, l) in self.layers.iter().enumerate() {
            z = (0..l.rows)
                .map(|r| {
                    let a = l.b[r] + dot(&l.w[r * l.cols..(r + 1) * l.cols], &z);
                    if i < last { a.tanh() } else { a }
                })
                .collect();
        }
        1.0 / (1.0 + (-z[0] as f64).exp())
    }
}

/// Dot product with eight independent accumulators (vectorizes; a single
/// running sum is one long dependency chain).
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0f32; 8];
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let tail: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in ca.zip(cb) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum::<f32>() + tail
}

/// The bundled model (card-aware, trained offline by `tools/train_cards.py`
/// on 1v1, free-for-all and team games).
pub fn default_model() -> &'static Mlp {
    static MODEL: std::sync::OnceLock<Mlp> = std::sync::OnceLock::new();
    MODEL.get_or_init(|| Mlp::from_json(include_str!("../data/value.json")).expect("bundled value model"))
}

/// The bundled 1v1 model (`data/value_duel.json`): the 2026-10-20 net, which
/// the team/free-for-all fixes did not improve in 1v1 (DEVELOPMENT.md).
pub fn duel_model() -> &'static Mlp {
    static MODEL: std::sync::OnceLock<Mlp> = std::sync::OnceLock::new();
    MODEL.get_or_init(|| Mlp::from_json(include_str!("../data/value_duel.json")).expect("bundled duel model"))
}

/// The bundled model for this game: the duel model when it started as 1v1.
pub fn bundled_for(g: &Game) -> &'static Mlp {
    if g.players.len() == 2 {
        duel_model()
    } else {
        default_model()
    }
}
