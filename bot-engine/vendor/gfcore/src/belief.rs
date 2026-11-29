//! Particle-filter beliefs about other players' hidden hands.
//!
//! Each tracked player has particles (candidate lists of hidden card models).
//! On each of their observed decisions, particles are forced to contain the
//! cards the action revealed, weighted by how highly the heuristic (our model
//! of the player) ranks the observed action with that hand, resampled, and
//! then advanced: revealed cards leave the hidden hand, refills arrive as
//! fresh random gifts. Uses only public information plus revealed cards.
use crate::cards::{Ab, Cat};
use crate::game::{Cmd, Game, HandCard};
use crate::policy;
use crate::rng::Rng;
use std::collections::HashMap;

pub const PARTICLES: usize = 32;

pub struct Belief {
    hands: HashMap<i64, Vec<Vec<u16>>>,
    rng: Rng,
    last_update: i64,
    /// Weight particles by how well they explain observed decisions; when
    /// false only hand sizes (and revealed cards) are tracked.
    pub weighted: bool,
}

fn public(g: &Game, c: &HandCard) -> bool {
    c.used && g.card(c.model).cat == Cat::Miracle
}

/// Refills a decision earns (consumed cards, pray, miracle growth); public.
pub fn refills(g: &Game, p: usize, cmd: &Cmd) -> usize {
    let Cmd::Use { ids, .. } = cmd else { return 0 };
    if ids.is_empty() {
        return if g.pending().is_none() { 1 } else { 0 };
    }
    let model = |id: i32| if id == 0 { g.virtual_trade() } else { g.players[p].cards.iter().find(|c| c.id == id).map_or(0, |c| c.model) };
    match g.card(model(ids[0])).ab {
        Ab::Discard => 0,
        Ab::Sacrifice => ids.len() - 1,
        Ab::Sell => 1,
        _ => ids.len(),
    }
}

/// Same action up to card instance ids (compared by model, in order); the
/// target only matters for targeted actions.
fn same_action(g: &Game, p: usize, a: &Cmd, b: &Cmd) -> bool {
    match (a, b) {
        (Cmd::Use { ids: x, target: t1, exchange: e1 }, Cmd::Use { ids: y, target: t2, exchange: e2 }) => {
            let model = |id: &i32| if *id == 0 { g.virtual_trade() } else { g.players[p].cards.iter().find(|c| c.id == *id).map_or(0, |c| c.model) };
            let targeted = x.first().is_some_and(|id| g.card(model(id)).targeted());
            (!targeted || t1 == t2) && e1 == e2 && x.len() == y.len() && x.iter().map(model).eq(y.iter().map(model))
        }
        _ => a == b,
    }
}

impl Belief {
    pub fn new(seed: u64) -> Self {
        Self { hands: HashMap::new(), rng: Rng::seeded(seed ^ 0xbe11ef), last_update: -1, weighted: true }
    }

    fn init(&mut self, g: &Game, p: usize) -> Vec<Vec<u16>> {
        // Opening hands are nine gifts; later joins estimate the size from GF.
        let n = if g.updates == 0 { 9 } else { crate::search::estimated_hand(g).round() as usize };
        let n = n.saturating_sub(g.players[p].cards.iter().filter(|c| public(g, c)).count()).max(1);
        (0..PARTICLES).map(|_| (0..n).map(|_| g.pool.sample(&mut self.rng)).collect()).collect()
    }

    /// Update on `actor`'s decision `cmd`, taken in state `before`.
    pub fn observe(&mut self, before: &Game, actor: usize, cmd: &Cmd) {
        if before.updates < self.last_update {
            self.hands.clear(); // a new game
        }
        self.last_update = before.updates;
        let id = before.players[actor].id;
        let mut particles = match self.hands.remove(&id) {
            Some(p) => p,
            None => self.init(before, actor),
        };
        let then = &before.players[actor];
        let revealed: Vec<HandCard> = match cmd {
            Cmd::Use { ids, .. } => ids.iter().filter_map(|i| then.cards.iter().find(|c| c.id == *i && !public(before, c))).copied().collect(),
            Cmd::Bought(_) => vec![],
        };
        let base = then.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1000;
        let mut weights = Vec::with_capacity(particles.len());
        for hand in particles.iter_mut() {
            // Condition on holding the revealed cards.
            for c in &revealed {
                if !hand.contains(&c.model) {
                    if hand.is_empty() {
                        hand.push(c.model);
                    } else {
                        let i = self.rng.below(hand.len());
                        hand[i] = c.model;
                    }
                }
            }
            if !self.weighted {
                weights.push(1.0);
                continue;
            }
            let mut s = before.clone();
            let sp = &mut s.players[actor];
            sp.cards.retain(|c| c.used && before.card(c.model).cat == Cat::Miracle);
            let mut rest = hand.clone();
            for c in &revealed {
                if let Some(i) = rest.iter().position(|&m| m == c.model) {
                    rest.swap_remove(i);
                }
                sp.cards.push(*c);
            }
            sp.cards.extend(rest.iter().enumerate().map(|(i, &model)| HandCard { id: base + i as i32, model, used: false, dream: false }));
            let ranked = policy::ranked(&s, actor, 3);
            let w = match ranked.iter().position(|r| same_action(&s, actor, &r.1, cmd)) {
                Some(0) => 1.0,
                Some(_) => 0.4,
                None => 0.05,
            };
            weights.push(w);
        }
        // Systematic resampling.
        let total: f64 = weights.iter().sum();
        let step = total / particles.len() as f64;
        let mut u = self.rng.random() * step;
        let (mut acc, mut j) = (weights[0], 0);
        let mut next = Vec::with_capacity(particles.len());
        for _ in 0..particles.len() {
            while u > acc && j + 1 < weights.len() {
                j += 1;
                acc += weights[j];
            }
            next.push(particles[j].clone());
            u += step;
        }
        // Advance: revealed cards leave the hidden hand; refills arrive.
        let draws = refills(before, actor, cmd);
        for hand in next.iter_mut() {
            for c in &revealed {
                if let Some(i) = hand.iter().position(|&m| m == c.model) {
                    hand.swap_remove(i);
                }
            }
            for _ in 0..draws {
                hand.push(before.pool.sample(&mut self.rng));
            }
        }
        self.hands.insert(id, next);
    }

    /// A hidden hand for player `id` drawn from its particles.
    pub fn sample(&self, id: i64, rng: &mut Rng) -> Option<Vec<u16>> {
        let p = self.hands.get(&id)?;
        Some(p[rng.below(p.len())].clone())
    }
}
