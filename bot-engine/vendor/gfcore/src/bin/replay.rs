//! Replays legacy-engine traces (seed + ordered commands) and checks that
//! the final state matches exactly. Usage: replay TRACES.jsonl [catalog]
use gfcore::cards::Catalog;
use gfcore::game::Pool;
use std::io::BufRead;
use std::sync::Arc;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cat = Arc::new(Catalog::load(&args.get(2).cloned().unwrap_or_else(Catalog::default_path)).unwrap());
    let pool = Arc::new(Pool::new(&cat, cat.legacy_pool()));
    let (mut ok, mut bad) = (0, 0);
    for line in std::io::BufReader::new(std::fs::File::open(&args[1]).unwrap()).lines() {
        let r: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        let diffs = gfcore::wire::replay_trace(&cat, &pool, &r);
        if diffs.is_empty() {
            ok += 1;
        } else {
            bad += 1;
            if bad <= 5 {
                eprintln!("seed {} n {}: {}", r["seed"], r["n"], diffs.join("; "));
            }
        }
    }
    println!("replayed {} games: {ok} identical, {bad} different", ok + bad);
    std::process::exit(if bad == 0 { 0 } else { 1 });
}
