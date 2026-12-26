//! Seat-swapped duels between agents. Usage:
//!   arena --a heur --b heur --games 1000 [--seed 0] [--threads 12]
//!   [--players N | --teams 1,2,1,2 [--lone]] [--tiebreak GF (0 = none, the default)]
use gfcore::arena::{duel, make_agent, multi, Agent, Table};
use gfcore::cards::Catalog;
use gfcore::game::Pool;
use std::sync::Arc;

fn agent(spec: &str) -> Box<dyn Agent> {
    make_agent(spec).unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str, d: &str| args.iter().position(|a| a == k).map_or(d.to_string(), |i| args[i + 1].clone());
    let cat = Arc::new(Catalog::load(&get("--catalog", &Catalog::default_path())).unwrap());
    let pool = Arc::new(Pool::new(&cat, cat.supported_pool()));
    let (a, b) = (get("--a", "heur"), get("--b", "heur"));
    let games: u64 = get("--games", "1000").parse().unwrap();
    let seed: u64 = get("--seed", "0").parse().unwrap();
    let threads: usize = get("--threads", "12").parse().unwrap();
    let t = std::time::Instant::now();
    let make = |i: usize| agent(if i == 0 { &a } else { &b });
    let players: usize = get("--players", "2").parse().unwrap();
    // --teams 1,2,1,2,1,2 assigns seats to teams (candidates play each side).
    let teams: Vec<i64> = get("--teams", "").split(',').filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect();
    let tiebreak = Some(get("--tiebreak", "0").parse::<i32>().unwrap()).filter(|&t| t > 0);
    let r = if players == 2 && teams.is_empty() {
        let luck = args.iter().any(|a| a == "--luck");
        let r = duel(&cat, &pool, seed..seed + games / 2, threads, &make, 3000, tiebreak, luck);
        let [g, p, l] = gfcore::arena::luck_report(&r.log);
        println!("per game {:.2}% ± {:.2} ({}) | seat-swapped pairs {:.2}% ± {:.2} ({})", g.0, g.1, g.2, p.0, p.1, p.2);
        if luck {
            println!("pairs, draw luck removed: {:.2}% ± {:.2}", l.0, l.1);
        }
        if let Some(path) = args.iter().position(|a| a == "--log").map(|i| args[i + 1].clone()) {
            let text: String = r.log.iter().map(|(s, seat, res, c)| format!("{s} {seat} {res} {c:.6}\n")).collect();
            std::fs::write(path, text).unwrap();
        }
        r
    } else {
        let distinct = {
            let mut ts = teams.clone();
            ts.sort_unstable();
            ts.dedup();
            ts.len() as u64
        };
        let per_seed = if teams.is_empty() { players as u64 } else { distinct };
        let lone = args.iter().any(|a| a == "--lone");
        let table = Table { players: players.max(teams.len()), teams: teams.clone(), lone, tiebreak };
        let r = multi(&cat, &pool, seed..seed + games / per_seed, &table, threads, &make);
        if teams.is_empty() {
            println!("free-for-all, {players} players: parity win share is {:.1}%", 100.0 / players as f64);
        } else if distinct > 2 {
            println!("{distinct} teams: parity win share is {:.1}%", 100.0 / distinct as f64);
        }
        r
    };
    let dt = t.elapsed().as_secs_f64();
    println!(
        "{a} vs {b}: {}-{}-{} (invalid {}) score {:.2}% ± {:.2}  | {:.1}s, {:.1} us/decision",
        r.wins, r.losses, r.draws, r.invalid, 100.0 * r.score(), 100.0 * r.margin(), dt,
        dt * 1e6 * threads as f64 / r.decisions.max(1) as f64
    );
}
