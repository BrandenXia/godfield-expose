//! Match loop, agents, and seat-swapped parallel evaluation.
use crate::cards::Catalog;
use crate::game::{Cmd, Error, Game, Pool};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

pub trait Agent: Send + Sync {
    fn act(&mut self, g: &Game, me: usize) -> Cmd;
    /// Sees every decision (any player) just before it is applied. Only the
    /// public parts of `before` and the played cards may be used.
    fn observe(&mut self, _before: &Game, _actor: usize, _cmd: &Cmd) {}
    /// Estimated P(win) for the acting player after its last decision, when
    /// the agent computed one (search); a soft training target for gendata.
    fn value(&self) -> Option<f64> {
        None
    }
}

/// Build an agent from a spec: `heur[:weights]` or `search[:k=10,w=64,h=2,t=1,...]`
/// (see `search::Config::parse`).
pub fn make_agent(spec: &str) -> Result<Box<dyn Agent>, String> {
    let (name, args) = spec.split_once(':').unwrap_or((spec, ""));
    match name {
        "heur" => Ok(Box::new(Heuristic(crate::policy::Params::parse(args)?))),
        "search" => Ok(Box::new(crate::search::Search::new(crate::search::Config::parse(args)?))),
        _ => Err(format!("unknown agent {spec}")),
    }
}

pub struct Heuristic(pub crate::policy::Params);
impl Agent for Heuristic {
    fn act(&mut self, g: &Game, me: usize) -> Cmd {
        crate::policy::decide_with(g, me, &self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    Over,
    Capped,
    Unsupported,
    Illegal,
}

/// Play until the game ends. `agents[i]` acts for seat i.
pub fn play(g: &mut Game, agents: &mut [Box<dyn Agent>], max_decisions: usize) -> (End, usize) {
    for n in 0..max_decisions {
        if g.over {
            return (End::Over, n);
        }
        let actor = g.awaiting();
        // Dream: the actor sees a disguised hand (live behaviour), decides on
        // that view, and the real game applies the chosen card ids.
        let dreaming = g.players[actor].has(crate::cards::curse::DREAM);
        let view = dreaming.then(|| {
            let mut v = g.clone();
            v.disguise_hand(actor, &mut crate::rng::Rng::seeded(g.updates as u64 * 31 + actor as u64));
            v
        });
        let mut cmd = agents[actor].act(view.as_ref().unwrap_or(g), actor);
        if let Some(v) = &view {
            // A choice the disguise made look legal is rejected; take the
            // next option (from the same view) that the real game accepts.
            if g.clone().step(actor, &cmd).is_err() {
                cmd = crate::policy::ranked(v, actor, 64)
                    .into_iter()
                    .map(|r| r.1)
                    .find(|c| g.clone().step(actor, c).is_ok())
                    // Nothing the disguised view offers is legal (e.g. it shows no
                    // weapon but one is held): the real options decide.
                    .unwrap_or_else(|| crate::policy::decide(g, actor));
            }
        }
        for a in agents.iter_mut() {
            a.observe(g, actor, &cmd);
        }
        match g.step(actor, &cmd) {
            Ok(()) => {}
            Err(Error::Unsupported(e)) => {
                if std::env::var("GF_DEBUG").is_ok() {
                    eprintln!("unsupported {e}: {cmd:?}");
                }
                return (End::Unsupported, n);
            }
            Err(Error::Illegal(e)) => {
                if std::env::var("GF_DEBUG").is_ok() {
                    eprintln!("illegal {e}: {cmd:?}");
                }
                return (End::Illegal, n);
            }
        }
    }
    (if g.over { End::Over } else { End::Capped }, max_decisions)
}

#[derive(Default, Debug, Clone)]
pub struct Tally {
    pub wins: usize,
    pub losses: usize,
    pub draws: usize,
    pub invalid: usize,
    pub decisions: usize,
}
impl Tally {
    pub fn games(&self) -> usize {
        self.wins + self.losses + self.draws
    }
    pub fn score(&self) -> f64 {
        (self.wins as f64 + 0.5 * self.draws as f64) / self.games().max(1) as f64
    }
    /// Approximate 95% half-width of the score.
    pub fn margin(&self) -> f64 {
        let n = self.games().max(1) as f64;
        let s = self.score();
        let var = (self.wins as f64 * (1.0 - s).powi(2) + self.losses as f64 * s * s + self.draws as f64 * (0.5 - s).powi(2)) / n;
        1.96 * (var / n).sqrt()
    }
}

/// 1v1 duels: each seed is played twice with seats swapped (identical deals).
/// `make(0)` builds the candidate, `make(1)` the baseline.
pub fn duel(
    cat: &Arc<Catalog>,
    pool: &Arc<Pool>,
    seeds: std::ops::Range<u64>,
    threads: usize,
    make: &(dyn Fn(usize) -> Box<dyn Agent> + Sync),
    max_decisions: usize,
    tiebreak: Option<i32>,
) -> Tally {
    let next = AtomicUsize::new(0);
    let jobs: Vec<(u64, usize)> = seeds.flat_map(|s| [(s, 0), (s, 1)]).collect();
    let results = std::sync::Mutex::new(Tally::default());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut local = Tally::default();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(seed, cand_seat)) = jobs.get(i) else { break };
                    let mut g = Game::new(cat.clone(), pool.clone(), 2, seed, tiebreak).expect("new game");
                    let mut agents: Vec<Box<dyn Agent>> = (0..2).map(|seat| make(if seat == cand_seat { 0 } else { 1 })).collect();
                    let (end, n) = play(&mut g, &mut agents, max_decisions);
                    local.decisions += n;
                    if end != End::Over {
                        local.invalid += 1;
                        continue;
                    }
                    match (g.players[cand_seat].alive(), g.players[1 - cand_seat].alive()) {
                        (true, false) => local.wins += 1,
                        (false, true) => local.losses += 1,
                        _ => local.draws += 1,
                    }
                }
                let mut r = results.lock().unwrap();
                r.wins += local.wins;
                r.losses += local.losses;
                r.draws += local.draws;
                r.invalid += local.invalid;
                r.decisions += local.decisions;
            });
        }
    });
    results.into_inner().unwrap()
}

/// Multiplayer evaluation. Free-for-all (`teams` empty): the candidate takes
/// each seat in turn against baselines; `wins` counts candidate victories, so
/// parity is 1/n. Teams (`teams[i]` = team id per seat): candidates play each
/// team in turn on the same deal; a win is a candidate-team victory, so parity
/// is 1/teams (see `Table::lone`).
pub struct Table {
    pub players: usize,
    /// Team per seat (empty = free-for-all).
    pub teams: Vec<i64>,
    /// One candidate agent per team; its allies use the baseline.
    pub lone: bool,
    /// GF at which Apocalypse (Sacrifice and devils) begins.
    pub tiebreak: Option<i32>,
}

pub fn multi(
    cat: &Arc<Catalog>,
    pool: &Arc<Pool>,
    seeds: std::ops::Range<u64>,
    table: &Table,
    threads: usize,
    make: &(dyn Fn(usize) -> Box<dyn Agent> + Sync),
) -> Tally {
    let Table { players, ref teams, lone, tiebreak } = *table;
    // Candidates play every team in turn on the same deal, so parity is
    // exactly 1/teams (with only teams 1 and 2, 2v2v2 parity was 29%, not
    // 33%: the third team sits last in turn order).
    let rotations: Vec<usize> = if teams.is_empty() {
        (0..players).collect()
    } else {
        let mut ts: Vec<usize> = teams.iter().map(|&t| t as usize).collect();
        ts.sort_unstable();
        ts.dedup();
        ts
    };
    let jobs: Vec<(u64, usize)> = seeds.flat_map(|s| rotations.iter().map(move |&r| (s, r))).collect();
    let next = AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Tally::default());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut local = Tally::default();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(seed, rot)) = jobs.get(i) else { break };
                    let mut g = Game::new(cat.clone(), pool.clone(), players, seed, tiebreak).expect("new game");
                    let candidate = |seat: usize| if teams.is_empty() { seat == rot } else { teams[seat] == rot as i64 };
                    for (seat, &t) in teams.iter().enumerate() {
                        g.players[seat].team = t;
                    }
                    // `lone`: only the candidate team's first seat runs the candidate agent.
                    let first = (0..players).find(|&s| candidate(s));
                    let agent_of = |s: usize| if candidate(s) && (!lone || Some(s) == first) { 0 } else { 1 };
                    let mut agents: Vec<Box<dyn Agent>> = (0..players).map(|s| make(agent_of(s))).collect();
                    let (end, n) = play(&mut g, &mut agents, 6000);
                    local.decisions += n;
                    if end != End::Over {
                        local.invalid += 1;
                        continue;
                    }
                    let w = g.winners();
                    if w.is_empty() {
                        local.draws += 1;
                    } else if w.iter().any(|&s| candidate(s)) {
                        local.wins += 1;
                    } else {
                        local.losses += 1;
                    }
                }
                let mut r = results.lock().unwrap();
                r.wins += local.wins;
                r.losses += local.losses;
                r.draws += local.draws;
                r.invalid += local.invalid;
                r.decisions += local.decisions;
            });
        }
    });
    results.into_inner().unwrap()
}
