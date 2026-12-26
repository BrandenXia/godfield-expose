//! Full-information self-play fine-tunes; retain upstream weights for comparison.
use gfcore::{game::Game, search::Config, value::Mlp};
use std::sync::{Arc, OnceLock};

pub fn configure(g: &Game, cfg: &mut Config) -> &'static str {
    // These v0.9.0 weights were tuned with heuristic candidate ordering.
    cfg.bundled_policy = false;
    static DUEL: OnceLock<Arc<Mlp>> = OnceLock::new();
    static MULTI: OnceLock<Arc<Mlp>> = OnceLock::new();
    static POLICY: OnceLock<serde_json::Value> = OnceLock::new();
    let duel = g.players.len() == 2;
    let (cache, text) = if duel {
        (&DUEL, include_str!("../models/fullinfo-duel.json"))
    } else {
        (&MULTI, include_str!("../models/fullinfo-multi.json"))
    };
    cfg.model = Some(
        cache
            .get_or_init(|| Arc::new(Mlp::from_json(text).expect("trained full-information model")))
            .clone(),
    );
    let mode = if duel {
        "duel"
    } else if g.players.iter().enumerate().any(|(i, p)| {
        p.team != 0
            && g.players
                .iter()
                .enumerate()
                .any(|(j, q)| i != j && p.team == q.team)
    }) {
        "team"
    } else {
        "ffa"
    };
    let profiles = POLICY.get_or_init(|| {
        serde_json::from_str(include_str!("../models/policy.json")).expect("trained policy")
    });
    for (name, value) in profiles[mode]["policy"].as_object().expect("mode policy") {
        cfg.params
            .set(name, value.as_f64().expect("policy weight"))
            .expect("known policy parameter");
    }
    mode
}
