//! The browser exposes the candidate list, while the upstream API only
//! returns the selected command. Compare the two on the same deals and RNG.
use crate::decision;
use gfcore::{
    arena::Agent,
    cards::Catalog,
    game::{Game, Pool},
    policy,
    search::Search,
};
use std::sync::Arc;

#[test]
fn default_recommendations_match_bundled_search() {
    let source = include_str!("../../extension/catalog.js");
    let json = source
        .split_once("const GODFIELD_CATALOG = ")
        .unwrap()
        .1
        .trim()
        .trim_end_matches(';');
    let catalog: serde_json::Value = serde_json::from_str(json).unwrap();
    let cat = Arc::new(Catalog::from_json(&catalog["models"].to_string()).unwrap());
    let pool = Arc::new(Pool::new(&cat, cat.supported_pool()));
    for (seats, teams) in [(2, false), (4, false), (4, true)] {
        let mut reranked = false;
        for seed in 300..308 {
            let mut g = Game::new(cat.clone(), pool.clone(), seats, seed, Some(100)).unwrap();
            if teams {
                for (i, p) in g.players.iter_mut().enumerate() {
                    p.team = 1 + (i % 2) as i64;
                }
            }
            for _ in 0..4 {
                if g.over {
                    break;
                }
                let me = g.awaiting();
                let cfg = decision::config(&g, me);
                assert!(cfg.bundled_policy && cfg.oracle == 2 && !cfg.dream);
                let expected = Search::new(cfg).act(&g, me);
                let actual = decision::decide(&g, false);
                if !g
                    .buy_offer()
                    .is_some_and(|id| g.card(id).price > g.players[me].cp)
                {
                    assert_eq!(
                        actual.ranked[actual.chosen].1, expected,
                        "seed {seed}, {seats} seats, teams {teams}"
                    );
                    reranked |= actual.ranked[0].1 != policy::ranked(&g, me, 1)[0].1;
                }
                g.step(me, &expected).unwrap();
            }
        }
        assert!(
            reranked,
            "policy never changed the lead option in {seats}-seat games, teams {teams}"
        );
    }
}
