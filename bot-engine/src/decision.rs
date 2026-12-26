//! Advisor-specific selection shared by the original and retrained profiles.
use gfcore::{
    game::{Cmd, Game},
    learned, policy,
    search::{Config, Search},
};

pub type Ranked = (f64, Cmd, &'static str);
pub struct Decision {
    pub ranked: Vec<Ranked>,
    pub values: Vec<(f64, usize)>,
    pub chosen: usize,
    pub margin: f64,
    pub screened: usize,
    pub baseline_count: usize,
}
impl Decision {
    pub fn mean(&self, i: usize) -> Option<f64> {
        let (sum, n) = self.values[i];
        (n > 0).then(|| sum / n as f64)
    }
}

pub fn config(g: &Game, me: usize) -> Config {
    Config {
        oracle: 2,
        dream: false,
        threads: 1,
        worlds: 32,
        bundled_policy: true,
        seed: g.updates as u64 ^ (g.players[me].id as u64 * 7919),
        ..Config::default()
    }
}

/// Use the same policy-guided shortlist in normal and expanded search.
pub fn decide(g: &Game, expanded: bool) -> Decision {
    let me = g.awaiting();
    let cfg = config(g, me);
    decide_with_config(g, expanded, &cfg)
}

/// Shared by the browser and offline training/tuning; config controls both
/// candidate ranking and rollout policy, as well as the value network.
pub fn decide_with_config(g: &Game, expanded: bool, cfg: &Config) -> Decision {
    let me = g.awaiting();
    // Search::act returns only a command. Mirror its candidate order here so
    // the panel can show all finalists, including the protected policy pick.
    let net = if cfg.bundled_policy {
        Some(learned::bundled_for(g))
    } else {
        cfg.policy.as_deref()
    };
    let width = net.map_or(cfg.k, |net| cfg.k.max(net.cands));
    let mut ranked = policy::ranked_with(g, me, width, &cfg.params);
    // The simulator resolves an unaffordable "yes" as a decline. Exclude
    // that duplicate outcome so a policy tie cannot display an impossible buy.
    if g.buy_offer()
        .is_some_and(|id| g.card(id).price > g.players[me].cp)
    {
        ranked.retain(|r| r.1 != Cmd::Bought(true));
    }
    if let Some(net) = net.filter(|_| ranked.len() > 1) {
        let gains = net.gains(g, me, &ranked);
        let mut order: Vec<_> = (0..gains.len()).collect();
        let best = order
            .iter()
            .copied()
            .max_by(|&a, &b| gains[a].total_cmp(&gains[b]))
            .unwrap_or(0);
        let top = if gains[best] > net.margin { best } else { 0 };
        order.sort_by(|&a, &b| gains[b].total_cmp(&gains[a]));
        order.retain(|&i| i != top);
        order.insert(0, top);
        ranked = order
            .into_iter()
            .take(cfg.k)
            .map(|i| ranked[i].clone())
            .collect();
    }
    let allied = g.living().any(|p| p != me && g.allied(me, p));
    let enemy = |c: &Cmd| match c {
        Cmd::Use {
            target: Some(t), ..
        } => g.index_of(*t).ok().filter(|&i| !g.allied(me, i)),
        _ => None,
    };
    // Retain the upstream focus-fire constraint for teams.
    let focus = (cfg.lock && allied)
        .then(|| ranked.first().and_then(|r| enemy(&r.1)))
        .flatten();
    if let Some(focus) = focus {
        ranked.retain(|r| enemy(&r.1).is_none_or(|i| i == focus));
    }
    let baseline_count = ranked.len();
    let mut screened = 0;
    if expanded && !ranked.is_empty() && g.buy_offer().is_none() {
        let mut pool = policy::ranked_with(g, me, 128, &cfg.params);
        if let Some(focus) = focus {
            pool.retain(|r| enemy(&r.1).is_none_or(|i| i == focus));
        }
        // Never displace the old shortlist. Extra moves must earn a place by
        // simulating real defense cards, elemental effects and pending attacks.
        if pool.len() > ranked.len() {
            let commands: Vec<_> = pool.iter().map(|r| r.1.clone()).collect();
            let mut pilot = cfg.clone();
            // Independent RNG from final scoring avoids reusing lucky pilot draws.
            pilot.seed ^= 0x5343_5245_454e;
            let values = Search::new(pilot).evaluate(g, me, &commands, 4);
            screened = pool.len();
            let mut order: Vec<_> = (0..pool.len()).filter(|&i| values[i].1 == 4).collect();
            order.sort_by(|&a, &b| {
                (values[b].0 / values[b].1 as f64)
                    .total_cmp(&(values[a].0 / values[a].1 as f64))
                    .then(a.cmp(&b))
            });
            for i in order {
                if ranked.len() >= baseline_count + 6 {
                    break;
                }
                if !ranked.iter().any(|r| r.1 == pool[i].1) {
                    ranked.push(pool[i].clone());
                }
            }
        }
    }
    let commands: Vec<_> = ranked.iter().map(|r| r.1.clone()).collect();
    let values = Search::new(cfg.clone()).evaluate(g, me, &commands, cfg.worlds);
    let mean = |i: usize| (values[i].1 > 0).then(|| values[i].0 / values[i].1 as f64);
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
    let chosen = if !ranked.is_empty()
        && mean(0).is_some()
        && mean(best).unwrap_or(-1.0) - mean(0).unwrap() > margin
    {
        best
    } else {
        0
    };
    Decision {
        ranked,
        values,
        chosen,
        margin,
        screened,
        baseline_count,
    }
}

/// Wider search introduces more chances for an optimistic leaf estimate. Keep
/// the shipped recommendation unless an added move clears a separate margin.
pub fn decide_guarded(g: &Game) -> Decision {
    decide_guarded_with_config(g, &config(g, g.awaiting()))
}

pub fn decide_guarded_with_config(g: &Game, cfg: &Config) -> Decision {
    let mut d = decide_with_config(g, true, cfg);
    if d.chosen >= d.baseline_count && d.baseline_count > 0 {
        let best = (0..d.baseline_count)
            .max_by(|&a, &b| {
                d.mean(a)
                    .unwrap_or(-1.0)
                    .total_cmp(&d.mean(b).unwrap_or(-1.0))
                    .then(b.cmp(&a))
            })
            .unwrap();
        let original = if d.mean(0).is_some()
            && d.mean(best).unwrap_or(-1.0) - d.mean(0).unwrap() > d.margin
        {
            best
        } else {
            0
        };
        if d.mean(d.chosen).unwrap_or(-1.0) - d.mean(original).unwrap_or(-1.0) <= 0.05 {
            d.chosen = original;
        }
    }
    d
}
