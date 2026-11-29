//! Determinized Monte Carlo search over the heuristic's best candidates.
//!
//! For each sampled world (other players' hidden cards redrawn, hand sizes
//! estimated, fresh RNG) every candidate is applied, the game is rolled out
//! with the heuristic for all players through a full round, and the value net
//! scores the result (or the real outcome if the game ended). Candidates share
//! each world and RNG seed (common random numbers). Only public information
//! and our own hand are used. With living allies it defers to the heuristic
//! (see `Config::teams`).
use crate::arena::Agent;
use crate::belief::Belief;
use crate::cards::Cat;
use crate::game::{Cmd, Game, HandCard};
use crate::policy;
use crate::rng::Rng;

#[derive(Clone, Debug)]
/// Spec keys in brackets; see `Config::parse`. Options other than k/w/t/s
/// are experiments that measured no gain unless noted (docs/DEVELOPMENT.md).
pub struct Config {
    /// [k] Candidates taken from the heuristic ranking.
    pub k: usize,
    /// [w] Sampled worlds (rollouts per candidate).
    pub worlds: usize,
    /// [h] Rollout length in turn boundaries before the value net scores the
    /// position (0 = play to the end of the game).
    pub turns: usize,
    /// [hr] Extend rollouts to at least one full round of living players
    /// (default; helped in free-for-all).
    pub round: bool,
    /// [ot] Opponent softmax temperature over their top-3 in rollouts (0 = best).
    pub temp: f64,
    /// [team] With living allies: 0 = defer to the heuristic, 1 = search
    /// everything (default since 2026-10-25: with a net that sees allies,
    /// team search beats deferral in 2v2/3v3 by ~3 points and in 2v2v2 by
    /// ~3), 2 = own turns only, 3 = defenses and purchases only, 4 = search
    /// only while all living enemies are on one side, else defer.
    pub teams: u8,
    /// [leaf] Leaf evaluation: 0 = value net, 1 = team HP share (diagnostic).
    pub leaf: u8,
    /// [hd] Sample hidden cards from the measured in-hand distribution (by
    /// game phase) instead of the gift distribution.
    pub hand_dist: bool,
    /// [t] Threads per decision; [s] RNG seed.
    pub threads: usize,
    pub seed: u64,
    /// [oracle] Diagnostics only (cheats): 1 = true hidden hand sizes,
    /// 2 = true hands, 3 = true hands for allies only.
    pub oracle: u8,
    /// [inf] Track hidden hands with a particle filter over observed decisions
    /// (1); 2 = track only hand sizes and revealed cards.
    pub infer: u8,
    /// [sh] Successive halving over candidates (same total rollout budget).
    pub halving: bool,
    /// [dr] Under Dream, treat our own visible cards as possibly disguised
    /// (live). Simulated games do not disguise cards, so arena runs may set 0.
    pub dream: bool,
    /// [orank] Rollout opponents pick the heuristic's i-th best move with the
    /// rank frequencies measured for rated human players (45% top, 14%, ...).
    pub opp_rank: bool,
    /// [eh] Endgame: when any living player's HP is at most this, roll out to
    /// the end of the game instead of scoring after a round (0 = off).
    pub endgame_hp: i32,
    /// [mg] Keep the heuristic's choice unless the best candidate's mean
    /// value beats it by more than this margin (default 0.02: the one-round
    /// leaf overrates deviations; +2.3 points in 1v1, see DEVELOPMENT.md).
    pub margin: f64,
    /// [mgf] The margin for a teamless player facing several enemy sides
    /// (free-for-all): default 0.01 (4p FFA: 0.04 / 0.02 / 0.01 / 0 scored
    /// 21.7 / 25 / 28.6 / 28.0% at parity 25%).
    pub margin_ffa: f64,
    /// [tl] With living allies, never attack a different enemy than the
    /// heuristic's choice (keeps the team's focus fire; default on).
    pub lock: bool,
    /// Heuristic weights for candidates and rollouts.
    pub params: policy::Params,
    /// [own.KEY] Separate heuristic weights for our own side's rollout moves.
    pub own: Option<policy::Params>,
    /// Value model (defaults to the bundled one).
    pub model: Option<std::sync::Arc<crate::value::Mlp>>,
}
impl Default for Config {
    fn default() -> Self {
        Self { k: 10, worlds: 64, turns: 2, round: true, temp: 0.0, teams: 1, leaf: 0, hand_dist: false, threads: 1, seed: 1, oracle: 0, infer: 0, halving: false, dream: true, opp_rank: false, endgame_hp: 0, margin: 0.02, margin_ffa: 0.01, lock: true, params: policy::Params::default(), own: None, model: None }
    }
}

impl Config {
    /// Parse `k=10,w=64,...`; `v=FILE` loads a value model and any other key
    /// sets a heuristic weight (e.g. `def_neutral=3.5`).
    pub fn parse(spec: &str) -> Result<Self, String> {
        let mut c = Self::default();
        for kv in spec.split(',').filter(|s| !s.is_empty()) {
            let (k, v) = kv.split_once('=').ok_or(format!("bad option {kv}"))?;
            if k == "v" {
                let text = std::fs::read_to_string(v).map_err(|e| format!("{v}: {e}"))?;
                c.model = Some(std::sync::Arc::new(crate::value::Mlp::from_json(&text)?));
                continue;
            }
            let x: f64 = v.parse().map_err(|_| format!("bad value {kv}"))?;
            match k {
                "k" => c.k = x as usize,
                "w" => c.worlds = x as usize,
                "h" => c.turns = x as usize,
                "hr" => c.round = x != 0.0,
                "ot" => c.temp = x,
                "team" => c.teams = x as u8,
                "leaf" => c.leaf = x as u8,
                "hd" => c.hand_dist = x != 0.0,
                "t" => c.threads = x as usize,
                "s" => c.seed = x as u64,
                "sh" => c.halving = x != 0.0,
                "dr" => c.dream = x != 0.0,
                "eh" => c.endgame_hp = x as i32,
                "orank" => c.opp_rank = x != 0.0,
                "mg" => c.margin = x,
                "mgf" => c.margin_ffa = x,
                "tl" => c.lock = x != 0.0,
                "oracle" => c.oracle = x as u8,
                "inf" => c.infer = x as u8,
                _ if k.starts_with("own.") => c.own.get_or_insert_with(|| c.params.clone()).set(&k[4..], x)?,
                _ => c.params.set(k, x)?,
            }
        }
        Ok(c)
    }
}

pub struct Search {
    pub cfg: Config,
    rng: Rng,
    /// Beliefs about hidden hands (when `infer` is on).
    belief: Belief,
    /// Our own player id (learned on the first decision), not tracked.
    me_id: Option<i64>,
    /// Mean rollout value of the last chosen candidate (None if not searched).
    last_value: Option<f64>,
}
impl Search {
    pub fn new(cfg: Config) -> Self {
        let rng = Rng::seeded(cfg.seed);
        let mut belief = Belief::new(cfg.seed);
        belief.weighted = cfg.infer != 2;
        Self { cfg, rng, belief, me_id: None, last_value: None }
    }
}

/// Redraw every other player's non-public cards (allies' hands are hidden
/// too). With a belief, hidden hands come from its particles; otherwise the
/// hand size is estimated from GF and cards are fresh gifts.
pub fn determinize(g: &Game, me: usize, rng: &mut Rng) -> Game {
    determinize_with(g, me, rng, 0, None, false, true)
}

/// Typical hidden hand size: about nine cards, growing ~0.12 per round
/// (measured in self-play; a round is one turn per living player).
pub fn estimated_hand(g: &Game) -> f64 {
    8.5 + 0.12 * g.gf as f64 / g.living().count().max(2) as f64
}

/// Cumulative in-hand weights per game phase (GF <10, <30, later), from
/// heuristic self-play (`examples/hand_weights.rs`), over simulable cards.
fn hand_weights(g: &Game) -> &'static [(Vec<u16>, Vec<f64>); 3] {
    static W: std::sync::OnceLock<[(Vec<u16>, Vec<f64>); 3]> = std::sync::OnceLock::new();
    W.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(include_str!("../data/hand_weights.json")).expect("hand weights");
        std::array::from_fn(|phase| {
            let row = &v["phases"][phase];
            let (mut models, mut cum, mut total) = (vec![], vec![], 0.0);
            for &m in &g.pool.models {
                let w = row[m as usize].as_f64().unwrap_or(0.0);
                if w > 0.0 {
                    total += w;
                    models.push(m);
                    cum.push(total);
                }
            }
            (models, cum)
        })
    })
}

fn hidden_card(g: &Game, rng: &mut Rng, by_hand: bool) -> u16 {
    if by_hand {
        let (models, cum) = &hand_weights(g)[if g.gf < 10 { 0 } else if g.gf < 30 { 1 } else { 2 }];
        if let Some(&total) = cum.last() {
            let x = rng.random() * total;
            return models[cum.partition_point(|&c| c <= x).min(models.len() - 1)];
        }
    }
    g.pool.sample(rng)
}

pub fn determinize_with(g: &Game, me: usize, rng: &mut Rng, oracle: u8, belief: Option<&Belief>, by_hand: bool, dream: bool) -> Game {
    let mut w = g.clone();
    if oracle == 2 {
        return w;
    }
    let cat = g.cat.clone();
    if dream && g.players[me].has(crate::cards::curse::DREAM) {
        // Our own hand as we see it may be disguised: sample what is real.
        w.disguise_hand(me, rng);
    }
    let public = |c: &HandCard| c.used && cat.get(c.model).cat == Cat::Miracle;
    for p in 0..w.players.len() {
        if p == me || !g.players[p].alive() || (oracle == 3 && g.allied(me, p)) {
            continue;
        }
        let hidden = g.players[p].cards.iter().filter(|c| !public(c)).count();
        let cards: Vec<u16> = match belief.and_then(|b| b.sample(g.players[p].id, rng)) {
            Some(hand) => hand,
            None => {
                let n = if oracle == 1 {
                    hidden
                } else {
                    (estimated_hand(g) + 2.0 * (rng.random() - 0.5)).round().clamp(1.0, 16.0) as usize
                };
                (0..n).map(|_| hidden_card(g, rng, by_hand)).collect()
            }
        };
        let pl = &mut w.players[p];
        pl.cards.retain(|c| public(c));
        for model in cards {
            let id = pl.next_id;
            pl.next_id += 1;
            pl.cards.push(HandCard { id, model, used: false, dream: false });
        }
    }
    w
}

/// Value for `me` in [0, 1]: the outcome if over, else the value net (or,
/// with `model` None, the team's share of living HP).
fn value(g: &Game, me: usize, model: Option<&crate::value::Mlp>) -> f64 {
    if g.over {
        let winners = g.winners();
        if winners.is_empty() {
            return 0.5;
        }
        return if winners.iter().any(|&w| g.allied(me, w)) { 1.0 } else { 0.0 };
    }
    match model {
        Some(m) => m.eval_game(g, me),
        None => {
            let hp = |mine: bool| g.living().filter(|&p| g.allied(me, p) == mine).map(|p| g.players[p].hp as f64).sum::<f64>();
            hp(true) / (hp(true) + hp(false)).max(1.0)
        }
    }
}

struct Rollout<'a> {
    me: usize,
    turns: usize,
    temp: f64,
    model: Option<&'a crate::value::Mlp>,
    w: &'a policy::Params,
    /// Weights for our own (and allies') future decisions in rollouts.
    own: &'a policy::Params,
    opp_rank: bool,
}

impl Rollout<'_> {
    fn run(&self, mut g: Game, cmd: &Cmd, rng: &mut Rng) -> Option<f64> {
        if g.step(self.me, cmd).is_err() {
            return None;
        }
        let stop = g.gf + self.turns as i32;
        for _ in 0..2000 {
            if g.over || (self.turns > 0 && g.gf >= stop && g.queue.is_empty()) {
                break;
            }
            let a = g.awaiting();
            let c = if self.opp_rank && !g.allied(a, self.me) {
                // Rated humans' choices by heuristic rank (tools/human_model.py).
                const RANKS: [f64; 10] = [0.447, 0.139, 0.095, 0.071, 0.053, 0.021, 0.021, 0.021, 0.021, 0.021];
                let r = policy::ranked_with(&g, a, 10, self.w);
                let total: f64 = RANKS[..r.len()].iter().sum();
                let mut u = rng.random() * total;
                let mut i = 0;
                while i + 1 < r.len() && u >= RANKS[i] {
                    u -= RANKS[i];
                    i += 1;
                }
                r[i].1.clone()
            } else if self.temp > 0.0 && !g.allied(a, self.me) {
                let r = policy::ranked_with(&g, a, 3, self.w);
                let weights: Vec<f64> = r.iter().map(|x| ((x.0 - r[0].0) / self.temp).exp()).collect();
                let mut u = rng.random() * weights.iter().sum::<f64>();
                let mut i = 0;
                while i + 1 < weights.len() && u >= weights[i] {
                    u -= weights[i];
                    i += 1;
                }
                r[i].1.clone()
            } else {
                policy::decide_with(&g, a, if g.allied(a, self.me) { self.own } else { self.w })
            };
            if g.step(a, &c).is_err() {
                break;
            }
        }
        Some(value(&g, self.me, self.model))
    }
}

impl Search {
    /// Roll every candidate out in `worlds` fresh sampled worlds; returns
    /// (sum, count) of values per candidate (failed applications are skipped).
    pub fn evaluate(&mut self, g: &Game, me: usize, cands: &[Cmd], worlds: usize) -> Vec<(f64, usize)> {
        let seeds: Vec<(u64, u64)> = (0..worlds).map(|_| (self.rng.below(u32::MAX as usize) as u64, self.rng.below(u32::MAX as usize) as u64)).collect();
        let model: &crate::value::Mlp = self.cfg.model.as_deref().unwrap_or_else(|| crate::value::bundled_for(g));
        let endgame = self.cfg.endgame_hp > 0 && g.living().any(|i| g.players[i].hp <= self.cfg.endgame_hp);
        let turns = if endgame {
            0
        } else if self.cfg.round {
            self.cfg.turns.max(g.living().count())
        } else {
            self.cfg.turns
        };
        let oracle = self.cfg.oracle;
        let params = &self.cfg.params;
        let belief = (self.cfg.infer > 0).then_some(&self.belief);
        let by_hand = self.cfg.hand_dist;
        let dream = self.cfg.dream;
        let own = self.cfg.own.as_ref().unwrap_or(params);
        let roll = Rollout { me, turns, temp: self.cfg.temp, model: (self.cfg.leaf == 0).then_some(model), w: params, own, opp_rank: self.cfg.opp_rank };
        let work = |chunk: &[(u64, u64)]| -> Vec<(f64, usize)> {
            let mut acc = vec![(0.0, 0usize); cands.len()];
            for &(ws, rs) in chunk {
                let mut wr = Rng::seeded(ws);
                let mut world = determinize_with(g, me, &mut wr, oracle, belief, by_hand, dream);
                world.rng = Rng::seeded(rs);
                let orng = Rng::seeded(rs ^ 0x0ff0);
                for (i, c) in cands.iter().enumerate() {
                    if let Some(v) = roll.run(world.clone(), c, &mut orng.clone()) {
                        acc[i].0 += v;
                        acc[i].1 += 1;
                    }
                }
            }
            acc
        };
        let parts: Vec<Vec<(f64, usize)>> = if self.cfg.threads <= 1 || seeds.len() < 2 {
            vec![work(&seeds)]
        } else {
            let size = seeds.len().div_ceil(self.cfg.threads);
            std::thread::scope(|s| {
                let hs: Vec<_> = seeds.chunks(size).map(|ch| s.spawn(move || work(ch))).collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            })
        };
        (0..cands.len()).map(|i| parts.iter().fold((0.0, 0), |a, p| (a.0 + p[i].0, a.1 + p[i].1))).collect()
    }

    /// Pick a candidate index. Uniform: every candidate gets `worlds` rollouts.
    /// Halving: the same total budget over rounds, dropping the worse half.
    pub fn choose(&mut self, g: &Game, me: usize, cands: &[Cmd]) -> usize {
        let mean = |t: (f64, usize)| if t.1 == 0 { -1.0 } else { t.0 / t.1 as f64 };
        let mut totals = vec![(0.0, 0usize); cands.len()];
        let mut alive: Vec<usize> = (0..cands.len()).collect();
        let rounds = if self.cfg.halving { (cands.len() as f64).log2().ceil().max(1.0) as usize } else { 1 };
        let budget = self.cfg.worlds * cands.len() / rounds;
        for _ in 0..rounds {
            let subset: Vec<Cmd> = alive.iter().map(|&i| cands[i].clone()).collect();
            let worlds = (budget / alive.len()).max(4);
            for (j, t) in self.evaluate(g, me, &subset, worlds).into_iter().enumerate() {
                totals[alive[j]].0 += t.0;
                totals[alive[j]].1 += t.1;
            }
            // The heuristic's choice cannot be simulated (unsupported rule, e.g.
            // Fog or a guardian): defer to it rather than to a simulable rival.
            if totals[0].1 == 0 {
                self.last_value = None;
                return 0;
            }
            // Stable sort keeps heuristic order among ties.
            alive.sort_by(|&a, &b| mean(totals[b]).total_cmp(&mean(totals[a])));
            let margin = if g.players[me].team == 0 && g.enemy_sides(me).len() > 1 { self.cfg.margin_ffa } else { self.cfg.margin };
            if rounds == 1 && mean(totals[alive[0]]) - mean(totals[0]) <= margin {
                self.last_value = Some(mean(totals[0]));
                return 0;
            }
            alive.truncate(alive.len().div_ceil(2).max(1));
            if alive.len() == 1 {
                break;
            }
        }
        self.last_value = Some(mean(totals[alive[0]]));
        alive[0]
    }
}

impl Agent for Search {
    fn observe(&mut self, before: &Game, actor: usize, cmd: &Cmd) {
        if self.cfg.infer > 0 && self.me_id != Some(before.players[actor].id) {
            self.belief.observe(before, actor, cmd);
        }
    }
    fn value(&self) -> Option<f64> {
        self.last_value
    }
    fn act(&mut self, g: &Game, me: usize) -> Cmd {
        self.me_id = Some(g.players[me].id);
        self.last_value = None;
        let ranked = policy::ranked_with(g, me, self.cfg.k, &self.cfg.params);
        let allies = g.living().any(|p| p != me && g.allied(me, p));
        let own_turn = g.pending().is_none() && g.buy_offer().is_none();
        let defer = allies && match self.cfg.teams {
            0 => true,
            2 => !own_turn,
            3 => own_turn,
            4 => g.enemy_sides(me).len() > 1,
            _ => false,
        };
        if ranked.len() <= 1 || defer {
            return ranked.into_iter().next().map_or_else(Cmd::pass, |r| r.1);
        }
        let mut cands: Vec<Cmd> = ranked.into_iter().map(|r| r.1).collect();
        if self.cfg.lock && allies {
            let enemy = |c: &Cmd| match c {
                Cmd::Use { target: Some(t), .. } => g.index_of(*t).ok().filter(|&i| !g.allied(me, i)),
                _ => None,
            };
            if let Some(focus) = enemy(&cands[0]) {
                cands.retain(|c| enemy(c).is_none_or(|i| i == focus));
            }
        }
        let best = self.choose(g, me, &cands);
        cands[best].clone()
    }
}

/// Coverage probe: simulate each of the heuristic's top `k` candidates in
/// `worlds` sampled worlds for one round of heuristic play and count how each
/// attempt ended ("ok", or the engine's unsupported/illegal reason). Used on
/// live positions to find rules the engine still lacks.
pub fn probe(g: &Game, me: usize, k: usize, worlds: usize, seed: u64) -> std::collections::BTreeMap<String, usize> {
    let mut out = std::collections::BTreeMap::new();
    let mut rng = Rng::seeded(seed);
    let cands: Vec<Cmd> = policy::ranked(g, me, k).into_iter().map(|r| r.1).collect();
    let turns = g.living().count().max(2);
    for _ in 0..worlds {
        let world = determinize(g, me, &mut rng);
        for c in &cands {
            let mut s = world.clone();
            let mut result = s.step(me, c).map(|_| ());
            let stop = s.gf + turns as i32;
            for _ in 0..2000 {
                if result.is_err() || s.over || (s.gf >= stop && s.queue.is_empty()) {
                    break;
                }
                let a = s.awaiting();
                let cmd = policy::decide(&s, a);
                let before = std::env::var("GF_DEBUG").is_ok().then(|| s.clone());
                result = s.step(a, &cmd).map(|_| ());
                if let (Err(e), Some(b)) = (&result, before) {
                    let models: Vec<String> = match &cmd {
                        Cmd::Use { ids, .. } => ids.iter().map(|i| b.players[a].cards.iter().find(|c| c.id == *i).map_or(format!("#{i}"), |c| b.card(c.model).name.clone())).collect(),
                        _ => vec![],
                    };
                    eprintln!("probe: {e:?} by seat {a} cmd {cmd:?} cards {models:?} living {:?}", b.living().collect::<Vec<_>>());
                }
            }
            let key = match result {
                Ok(()) => "ok".to_string(),
                Err(crate::game::Error::Unsupported(m)) => format!("unsupported: {m}"),
                Err(crate::game::Error::Illegal(m)) => format!("illegal: {m}"),
            };
            *out.entry(key).or_insert(0) += 1;
        }
    }
    out
}
