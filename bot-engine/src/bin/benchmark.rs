//! Offline, paired comparisons of the shipped and expanded advisor on identical deals.
use gfcore::{
    cards::Catalog,
    game::{Error, Game, Pool},
    value,
};
use godfield_advisor::decision;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

#[derive(Default)]
struct Calibration {
    n: usize,
    sum: f64,
    actual: f64,
    brier: f64,
    logloss: f64,
    bins: [[f64; 3]; 10],
}
impl Calibration {
    fn add(&mut self, p: f64, y: f64) {
        self.n += 1;
        self.sum += p;
        self.actual += y;
        self.brier += (p - y).powi(2);
        let q = p.clamp(1e-6, 1.0 - 1e-6);
        self.logloss -= y * q.ln() + (1.0 - y) * (1.0 - q).ln();
        let b = &mut self.bins[((p * 10.0) as usize).min(9)];
        b[0] += 1.0;
        b[1] += p;
        b[2] += y;
    }
    fn report(&self) -> Value {
        let n = self.n.max(1) as f64;
        json!({"positions":self.n,"predicted":self.sum/n,"actual":self.actual/n,
            "brier":self.brier/n,"logLoss":self.logloss/n,
            "ece":self.bins.iter().map(|b|(b[1]-b[2]).abs()).sum::<f64>()/n,
            "bins":self.bins})
    }
}
struct Match {
    score: Option<f64>,
    error: Option<String>,
    decisions: usize,
    times: [Vec<f64>; 2],
    extra: usize,
    samples: Vec<(bool, f64, f64)>,
    witness: Option<Value>,
}
impl Match {
    fn save(&self) -> Value {
        json!({"score":self.score,"error":self.error,"decisions":self.decisions,
            "times":self.times,"extra":self.extra,"samples":self.samples,"witness":self.witness})
    }
    fn load(v: Value) -> Self {
        Self {
            score: v["score"].as_f64(),
            error: v["error"].as_str().map(str::to_owned),
            decisions: v["decisions"].as_u64().unwrap() as usize,
            times: serde_json::from_value(v["times"].clone()).unwrap(),
            extra: v["extra"].as_u64().unwrap() as usize,
            samples: serde_json::from_value(v["samples"].clone()).unwrap(),
            witness: if v["witness"].is_null() {
                None
            } else {
                Some(v["witness"].clone())
            },
        }
    }
}
fn state(g: &Game) -> Value {
    json!({"status":"playing","updateCount":g.updates,"players":g.players.iter().map(|p|json!({
        "id":p.id,"name":format!("Player {}",p.id),"hp":p.hp,"mp":p.mp,"cp":p.cp,"team":p.team,"dead":p.dead,
        "curses":gfcore::cards::curse::names(p.curses),"guardian":if p.guardian==0 {None} else {g.cat.guardians.get(p.guardian as usize-1)},
        "confusionCount":p.confused,"itemsAvailable":true,"itemsTruncated":false,
        "items":p.cards.iter().map(|c|json!({"id":c.id,"modelId":c.model,"used":c.used})).collect::<Vec<_>>()
    })).collect::<Vec<_>>(),"decision":{"complete":true,"gf":g.gf,"tiebreakGF":g.tiebreak,"attackTurnPlayerId":g.players[g.turn].id,"attacks":[]}})
}
fn play(
    cat: Arc<Catalog>,
    pool: Arc<Pool>,
    seed: u64,
    seat: usize,
    mode: &str,
    guard: bool,
    profile: Option<&gfcore::search::Config>,
) -> Match {
    let n = if mode == "duel" { 2 } else { 4 };
    let mut g = Game::new(cat, pool, n, seed, Some(150)).unwrap();
    if mode == "team" {
        for (i, p) in g.players.iter_mut().enumerate() {
            p.team = 1 + (i % 2) as i64;
        }
    }
    let candidate = |g: &Game, i: usize| {
        if mode == "team" {
            g.players[i].team == g.players[seat].team
        } else {
            i == seat
        }
    };
    let mut out = Match {
        score: None,
        error: None,
        decisions: 0,
        times: Default::default(),
        extra: 0,
        samples: vec![],
        witness: None,
    };
    let mut predictions = vec![];
    let mut last_gf = -10;
    // Unlike upstream arena::play, do not disguise Dream hands: both agents
    // intentionally have full information, matching the browser integration.
    for _ in 0..3000 {
        if g.over {
            break;
        }
        if g.queue.is_empty() && g.gf >= last_gf + 4 {
            last_gf = g.gf;
            for i in g.living() {
                let model = if candidate(&g, i) {
                    profile
                        .and_then(|c| c.model.as_deref())
                        .unwrap_or_else(|| value::bundled_for(&g))
                } else {
                    value::bundled_for(&g)
                };
                predictions.push((i, candidate(&g, i), model.eval_game(&g, i)));
            }
        }
        let actor = g.awaiting();
        let expanded = candidate(&g, actor);
        let start = Instant::now();
        let d = if expanded && profile.is_some() {
            let mut cfg = profile.unwrap().clone();
            cfg.seed = decision::config(&g, actor).seed;
            decision::decide_with_config(&g, false, &cfg)
        } else if expanded && guard {
            decision::decide_guarded(&g)
        } else {
            decision::decide(&g, expanded)
        };
        out.times[expanded as usize].push(start.elapsed().as_secs_f64() * 1000.0);
        out.decisions += 1;
        if d.ranked.is_empty() {
            out.error = Some("no candidates".into());
            return out;
        }
        if expanded && d.chosen >= d.baseline_count {
            out.extra += 1;
            if out.witness.is_none() && g.queue.is_empty() && g.players.iter().all(|p| p.debt == 0)
            {
                out.witness = Some(
                    json!({"state":state(&g),"command":d.ranked[d.chosen].1.to_json(),"baseline":d.ranked[..d.baseline_count].iter().map(|r|r.1.to_json()).collect::<Vec<_>>()}),
                );
            }
        }
        match g.step(actor, &d.ranked[d.chosen].1) {
            Ok(()) => {}
            Err(e) => {
                out.error = Some(match e {
                    Error::Illegal(s) => format!("illegal: {s}"),
                    Error::Unsupported(s) => format!("unsupported: {s}"),
                });
                return out;
            }
        }
    }
    if !g.over {
        out.error = Some("decision cap".into());
        return out;
    }
    let winners = g.winners();
    let score = |i| {
        if winners.is_empty() {
            0.5
        } else if winners.iter().any(|&w| g.allied(w, i)) {
            1.0
        } else {
            0.0
        }
    };
    out.score = Some(score(seat));
    out.samples = predictions
        .into_iter()
        .map(|(i, e, p)| (e, p, score(i)))
        .collect();
    out
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(
        args.len() == 8 || args.len() == 9,
        "catalog pairs seed mode threads output guard|broad"
    );
    let guard = args[7] == "guard";
    let profile_json = args
        .get(8)
        .map(|p| serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).unwrap());
    let profile = profile_json.as_ref().map(|v| {
        let mut cfg = gfcore::search::Config::default();
        // Historical custom profiles use heuristic shortlists. Allow explicit
        // comparisons that retain the new default learned ranking as well.
        cfg.bundled_policy = v["bundledPolicy"] == true;
        cfg.oracle = 2;
        cfg.dream = false;
        cfg.worlds = 32;
        if let Some(p) = v["model"].as_str() {
            cfg.model = Some(Arc::new(
                value::Mlp::from_json(&std::fs::read_to_string(p).unwrap()).unwrap(),
            ));
        }
        if let Some(weights) = v["policy"].as_object() {
            for (k, x) in weights {
                cfg.params.set(k, x.as_f64().unwrap()).unwrap();
            }
        }
        if let Some(x) = v["margin"].as_f64() {
            cfg.margin = x;
            cfg.margin_ffa = x;
        }
        cfg
    });
    let cat = Arc::new(Catalog::load(&args[1]).unwrap());
    let pool = Arc::new(Pool::new(&cat, cat.supported_pool()));
    let pairs: usize = args[2].parse().unwrap();
    let seed: u64 = args[3].parse().unwrap();
    let mode = &args[4];
    assert!(pairs > 0 && ["duel", "ffa", "team"].contains(&mode.as_str()));
    let rotations = if mode == "ffa" { 4 } else { 2 };
    let threads: usize = args[5].parse().unwrap();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let start = Instant::now();
    let checkpoint = std::path::PathBuf::from(format!("{}.parts", args[6]));
    std::fs::create_dir_all(&checkpoint).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let cat = cat.clone();
            let pool = pool.clone();
            let next = &next;
            let results = &results;
            let profile = profile.as_ref();
            let checkpoint = &checkpoint;
            scope.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= pairs {
                    break;
                }
                let path = checkpoint.join(format!("{i}.json"));
                let matches: Vec<_> = if path.exists() {
                    let v: Vec<Value> =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    v.into_iter().map(Match::load).collect()
                } else {
                    let matches: Vec<_> = (0..rotations)
                        .map(|seat| {
                            play(
                                cat.clone(),
                                pool.clone(),
                                seed + i as u64,
                                seat,
                                mode,
                                guard,
                                profile,
                            )
                        })
                        .collect();
                    let tmp = path.with_extension("tmp");
                    std::fs::write(
                        &tmp,
                        serde_json::to_vec(&matches.iter().map(Match::save).collect::<Vec<_>>())
                            .unwrap(),
                    )
                    .unwrap();
                    std::fs::rename(tmp, path).unwrap();
                    matches
                };
                let mut r = results.lock().unwrap();
                r.push((i, matches));
                if r.len() % 16 == 0 {
                    eprintln!(
                        "completed {}/{} deal groups ({:.1}s)",
                        r.len(),
                        pairs,
                        start.elapsed().as_secs_f64()
                    );
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let mut groups = vec![];
    let mut win_shares = vec![];
    let mut wins = 0;
    let mut losses = 0;
    let mut draws = 0;
    let mut errors = std::collections::BTreeMap::new();
    let mut times: [Vec<f64>; 2] = Default::default();
    let mut calibration: [Calibration; 2] = Default::default();
    let mut decisions = 0;
    let mut extra = 0;
    let mut witnesses = vec![];
    for (_, matches) in results {
        let valid = matches.iter().all(|m| m.score.is_some());
        if valid {
            groups.push(matches.iter().map(|m| m.score.unwrap()).sum::<f64>() / rotations as f64);
            win_shares.push(
                matches
                    .iter()
                    .map(|m| {
                        let s = m.score.unwrap();
                        if mode == "ffa" && s == 0.5 {
                            0.25
                        } else {
                            s
                        }
                    })
                    .sum::<f64>()
                    / rotations as f64,
            );
        }
        for m in matches {
            if let Some(e) = m.error {
                *errors.entry(e).or_insert(0usize) += 1;
            }
            if valid {
                let s = m.score.unwrap();
                if s == 1.0 {
                    wins += 1;
                } else if s == 0.0 {
                    losses += 1;
                } else {
                    draws += 1;
                }
                for (e, p, y) in m.samples {
                    calibration[e as usize].add(p, y);
                }
            }
            for (i, t) in m.times.into_iter().enumerate() {
                times[i].extend(t);
            }
            decisions += m.decisions;
            extra += m.extra;
            if witnesses.len() < 3 {
                if let Some(w) = m.witness {
                    witnesses.push(w);
                }
            }
        }
    }
    let n = groups.len();
    let mean = groups.iter().sum::<f64>() / n.max(1) as f64;
    let se = if n > 1 {
        (groups.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / (n * (n - 1)) as f64).sqrt()
    } else {
        0.0
    };
    let timing:Vec<_>=times.iter_mut().map(|t|{t.sort_by(f64::total_cmp);let n=t.len();json!({"decisions":n,"meanMs":t.iter().sum::<f64>()/n.max(1) as f64,"p95Ms":t.get(n*95/100),"maxMs":t.last()})}).collect();
    let win_share = win_shares.iter().sum::<f64>() / n.max(1) as f64;
    let share_se = if n > 1 {
        (win_shares
            .iter()
            .map(|s| (s - win_share).powi(2))
            .sum::<f64>()
            / (n * (n - 1)) as f64)
            .sqrt()
    } else {
        0.0
    };
    let report = json!({"variant":if profile.is_some(){"profile"}else if guard {"guard"} else {"broad"},"profile":profile_json,"mode":mode,"seed":seed,"dealGroups":pairs,"rotations":rotations,"completeGroups":n,
        "winShareScore":win_share,"winShare95Interval":[win_share-1.96*share_se,win_share+1.96*share_se],
        "wins":wins,"losses":losses,"draws":draws,"score":mean,"paired95Interval":[mean-1.96*se,mean+1.96*se],
        "errors":errors,"decisions":decisions,"expandedSelections":extra,"timingBaselineExpanded":timing,
        "calibrationBaselineExpanded":[calibration[0].report(),calibration[1].report()],"seconds":start.elapsed().as_secs_f64(),"witnesses":witnesses});
    std::fs::write(&args[6], serde_json::to_string_pretty(&report).unwrap()).unwrap();
    println!(
        "{}",
        json!({"mode":mode,"games":n*rotations,"score":mean,"paired95Interval":report["paired95Interval"],"errors":report["errors"],"seconds":report["seconds"],"output":args[6]})
    );
}
