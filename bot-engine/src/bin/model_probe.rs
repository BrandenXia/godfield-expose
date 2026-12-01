//! Export actual Rust inference and its inputs for independent PyTorch checks.
use gfcore::{
    cards::Catalog,
    game::{Game, Pool},
    policy,
    value::{self, Mlp},
};
use serde_json::json;
use std::sync::Arc;
fn main() {
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(a.len(), 4, "catalog model duel|ffa|team");
    let cat = Arc::new(Catalog::load(&a[1]).unwrap());
    let pool = Arc::new(Pool::new(&cat, cat.supported_pool()));
    let model = Mlp::from_json(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    let mut rows = vec![];
    for seed in 0..16 {
        let mut g = Game::new(
            cat.clone(),
            pool.clone(),
            if a[3] == "duel" { 2 } else { 4 },
            80000000 + seed,
            Some(150),
        )
        .unwrap();
        if a[3] == "team" {
            for (i, p) in g.players.iter_mut().enumerate() {
                p.team = 1 + (i % 2) as i64;
            }
        }
        for step in 0..24 {
            if g.over {
                break;
            }
            if step % 4 == 0 && g.queue.is_empty() {
                for me in g.living() {
                    rows.push(json!({"features":value::features(&g,me).to_vec(),"cards":value::card_lists(&g,me),"prediction":model.eval_game(&g,me)}));
                }
            }
            let me = g.awaiting();
            let r = policy::ranked_with(&g, me, 1, &policy::Params::default());
            g.step(me, &r[0].1).unwrap();
        }
    }
    println!("{}", json!(rows));
}
