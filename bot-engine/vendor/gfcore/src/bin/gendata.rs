//! Self-play value data: rows of f32 [label, features...] at turn starts.
//! Usage: gendata OUT.bin [--games 100000] [--seed 0] [--eps 0.1] [--threads 12] [--agent heur]
//!   [--players 2|lo-hi | --teams | --layout 1,2,1,2] [--keep 0.35] [--tiebreak GF|lo-hi]
//!   [--cards] [--q] [--wide P: share of moves drawn from every legal option]
//! `--q` (search agents) also writes OUT.bin.q: per row, f32 the search's value
//! estimate for that player at that decision (1 - v for the other player in a
//! 2-player game), NaN where none was computed (random or unsearched moves).
use gfcore::arena::make_agent;
use gfcore::cards::Catalog;
use gfcore::game::{Game, Pool};
use gfcore::rng::Rng;
use gfcore::value::{card_lists, features, CARD_SLOTS, FEATURES};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str, d: &str| args.iter().position(|a| a == k).map_or(d.to_string(), |i| args[i + 1].clone());
    let games: u64 = get("--games", "100000").parse().unwrap();
    let seed0: u64 = get("--seed", "0").parse().unwrap();
    let eps: f64 = get("--eps", "0.1").parse().unwrap();
    let wide: f64 = get("--wide", "0").parse().unwrap();
    let threads: usize = get("--threads", "12").parse().unwrap();
    let keep: f64 = get("--keep", "0.35").parse().unwrap();
    let agent = get("--agent", "heur");
    // --teams: random team layouts (2v2, 3v3, 2v2v2, 4v4, 1v2...) instead of FFA.
    let teams = args.iter().any(|a| a == "--teams");
    // --layout 1,2,1,2: one fixed team layout for every game.
    let fixed: Vec<i64> = get("--layout", "").split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
    const LAYOUTS: [&[i64]; 6] = [&[1, 2, 1, 2], &[1, 2, 1, 2, 1, 2], &[1, 2, 3, 1, 2, 3], &[1, 2, 1, 2, 1, 2, 1, 2], &[1, 2, 2], &[1, 1, 2, 2, 0]];
    // --players 2 or a range like 2-5 (free-for-all), drawn per game.
    let players = get("--players", "2");
    let (lo, hi): (usize, usize) = match players.split_once('-') {
        Some((a, b)) => (a.parse().unwrap(), b.parse().unwrap()),
        None => (players.parse().unwrap(), players.parse().unwrap()),
    };
    // --tiebreak 100 or a range like 30-100 drawn per game (default: none).
    let tb = get("--tiebreak", "0");
    let (tb_lo, tb_hi): (i32, i32) = match tb.split_once('-') {
        Some((a, b)) => (a.parse().unwrap(), b.parse().unwrap()),
        None => (tb.parse().unwrap(), tb.parse().unwrap()),
    };
    let cat = Arc::new(Catalog::load(&Catalog::default_path()).unwrap());
    let pool = Arc::new(Pool::new(&cat, cat.supported_pool()));
    let out = Mutex::new(std::io::BufWriter::new(std::fs::File::create(&args[1]).unwrap()));
    // --cards: also write OUT.cards, u16 card tokens (value::card_lists) per row.
    let cards_out = args.iter().any(|a| a == "--cards").then(|| Mutex::new(std::io::BufWriter::new(std::fs::File::create(format!("{}.cards", args[1])).unwrap())));
    let q_out = args.iter().any(|a| a == "--q").then(|| Mutex::new(std::io::BufWriter::new(std::fs::File::create(format!("{}.q", args[1])).unwrap())));
    let next = AtomicU64::new(0);
    let rows = AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut agents: Vec<_> = (0..hi.max(8)).map(|_| make_agent(&agent).unwrap()).collect();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= games {
                        break;
                    }
                    let seed = seed0 + i;
                    let mut rng = Rng::seeded(seed ^ 0x5eed);
                    let layout: &[i64] = if !fixed.is_empty() { &fixed } else if teams { LAYOUTS[rng.below(LAYOUTS.len())] } else { &[] };
                    let n = if !layout.is_empty() { layout.len() } else { lo + rng.below(hi - lo + 1) };
                    let tiebreak = (tb_hi > 0).then(|| tb_lo + rng.below((tb_hi - tb_lo + 1) as usize) as i32);
                    let mut g = Game::new(cat.clone(), pool.clone(), n, seed, tiebreak).unwrap();
                    for (p, &t) in layout.iter().enumerate() {
                        g.players[p].team = t;
                    }
                    let mut samples: Vec<(usize, [f32; FEATURES], [[u16; CARD_SLOTS]; 3], f32)> = vec![];
                    let mut ok = true;
                    for _ in 0..6000 {
                        if g.over {
                            break;
                        }
                        let a = g.awaiting();
                        let first = samples.len();
                        if g.queue.is_empty() && rng.random() < keep {
                            for p in 0..n {
                                if g.players[p].alive() {
                                    samples.push((p, features(&g, p), if cards_out.is_some() { card_lists(&g, p) } else { [[0; CARD_SLOTS]; 3] }, f32::NAN));
                                }
                            }
                        }
                        let cmd = if wide > 0.0 && rng.random() < wide {
                            // Any enumerated option: states the policies never choose
                            // (e.g. Heaven Herb on oneself) must still be valued right.
                            let r = gfcore::policy::ranked(&g, a, 80);
                            r[rng.below(r.len())].1.clone()
                        } else if rng.random() < eps {
                            let r = gfcore::policy::ranked(&g, a, 4);
                            r[rng.below(r.len())].1.clone()
                        } else {
                            let cmd = agents[a].act(&g, a);
                            if let Some(v) = agents[a].value() {
                                for s in &mut samples[first..] {
                                    s.3 = if s.0 == a { v as f32 } else if n == 2 { 1.0 - v as f32 } else { f32::NAN };
                                }
                            }
                            cmd
                        };
                        if g.step(a, &cmd).is_err() {
                            ok = false;
                            break;
                        }
                    }
                    if !ok || !g.over {
                        continue;
                    }
                    let w = g.winners();
                    let mut buf = Vec::with_capacity(samples.len() * (FEATURES + 1) * 4);
                    let mut cbuf = Vec::with_capacity(samples.len() * 3 * CARD_SLOTS * 2);
                    let mut qbuf = Vec::with_capacity(samples.len() * 4);
                    for (p, f, cards, q) in &samples {
                        qbuf.extend_from_slice(&q.to_le_bytes());
                        for slot in cards {
                            for t in slot {
                                cbuf.extend_from_slice(&t.to_le_bytes());
                            }
                        }
                        let label = if w.is_empty() { 0.5 } else if w.iter().any(|&x| g.allied(x, *p)) { 1.0 } else { 0.0 };
                        buf.extend_from_slice(&(label as f32).to_le_bytes());
                        for x in f {
                            buf.extend_from_slice(&x.to_le_bytes());
                        }
                    }
                    rows.fetch_add(samples.len() as u64, Ordering::Relaxed);
                    let mut o = out.lock().unwrap();
                    o.write_all(&buf).unwrap();
                    if let Some(c) = &cards_out {
                        c.lock().unwrap().write_all(&cbuf).unwrap();
                    }
                    if let Some(c) = &q_out {
                        c.lock().unwrap().write_all(&qbuf).unwrap();
                    }
                    drop(o);
                }
            });
        }
    });
    println!("wrote {} rows of {} features", rows.load(Ordering::Relaxed), FEATURES);
}
