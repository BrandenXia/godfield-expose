//! Python bindings (feature `python`): live decisions and scripted matches.
use crate::arena::{make_agent, Agent};
use crate::cards::Catalog;
use crate::game::{Cmd, Game, Pool};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

fn err(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}

#[pyclass(frozen)]
struct Core {
    cat: Arc<Catalog>,
    pool: Arc<Pool>,
}

#[pymethods]
impl Core {
    #[new]
    fn new(catalog_json: &str) -> PyResult<Self> {
        let cat = Arc::new(Catalog::from_json(catalog_json).map_err(err)?);
        let pool = Arc::new(Pool::new(&cat, cat.supported_pool()));
        Ok(Self { cat, pool })
    }
    /// Decide from a public request; returns {"command": ...}. Commands in
    /// `avoid` (e.g. ones the server just rejected) are never returned when
    /// the heuristic offers any alternative. Stateless: see `brain` for an
    /// agent that remembers observations across decisions.
    #[pyo3(signature = (request_json, agent="heur", avoid_json=None))]
    fn decide(&self, py: Python<'_>, request_json: &str, agent: &str, avoid_json: Option<&str>) -> PyResult<String> {
        let mut a = make_agent(agent).map_err(err)?;
        decide_with(&self.cat, &self.pool, a.as_mut(), py, request_json, avoid_json)
    }
    /// A persistent agent for one game (keeps beliefs about hidden hands).
    fn brain(&self, agent: &str) -> PyResult<Brain> {
        Ok(Brain { cat: self.cat.clone(), pool: self.pool.clone(), agent: make_agent(agent).map_err(err)? })
    }
    /// Coverage probe on a public request: how simulations of the top `k`
    /// candidates end over `worlds` sampled worlds (see `search::probe`).
    #[pyo3(signature = (request_json, k=10, worlds=8))]
    fn probe(&self, request_json: &str, k: usize, worlds: usize) -> PyResult<String> {
        let r: Value = serde_json::from_str(request_json).map_err(err)?;
        let (g, me) = crate::wire::from_request(self.cat.clone(), self.pool.clone(), &r).map_err(err)?;
        Ok(json!(crate::search::probe(&g, me, k, worlds, 7)).to_string())
    }
    /// Hindsight review (offline analysis only: the request may carry the
    /// opponents' real hands). Scores the heuristic's top `k` candidates plus
    /// `command_json` with `worlds` rollouts on the exact position; returns
    /// {"values": [...], "kinds": [...], "chosen": index}.
    #[pyo3(signature = (request_json, command_json, k=10, worlds=64))]
    fn review(&self, request_json: &str, command_json: &str, k: usize, worlds: usize) -> PyResult<String> {
        let r: Value = serde_json::from_str(request_json).map_err(err)?;
        let (g, me) = crate::wire::from_request(self.cat.clone(), self.pool.clone(), &r).map_err(err)?;
        let chosen = Cmd::from_json(&serde_json::from_str(command_json).map_err(err)?).map_err(err)?;
        let ranked = crate::policy::ranked(&g, me, k);
        let mut cands: Vec<Cmd> = ranked.iter().map(|x| x.1.clone()).collect();
        let mut kinds: Vec<&str> = ranked.iter().map(|x| x.2).collect();
        let scores: Vec<f64> = ranked.iter().map(|x| x.0).collect();
        let at = match cands.iter().position(|c| *c == chosen) {
            Some(i) => i,
            None => {
                cands.push(chosen);
                kinds.push("other");
                cands.len() - 1
            }
        };
        let mut search = crate::search::Search::new(crate::search::Config::parse("oracle=2").map_err(err)?);
        let values: Vec<Option<f64>> = search.evaluate(&g, me, &cands, worlds).into_iter().map(|(s, n)| (n > 0).then(|| s / n as f64)).collect();
        Ok(json!({"values": values, "kinds": kinds, "chosen": at, "scores": scores}).to_string())
    }
    #[pyo3(signature = (players=2, seed=0, tiebreak=None))]
    fn new_match(&self, players: usize, seed: u64, tiebreak: Option<i32>) -> PyResult<Match> {
        let g = Game::new(self.cat.clone(), self.pool.clone(), players, seed, tiebreak).map_err(|e| err(format!("{e:?}")))?;
        Ok(Match { g, agents: HashMap::new() })
    }
}

fn decide_with(cat: &Arc<Catalog>, pool: &Arc<Pool>, a: &mut dyn Agent, py: Python<'_>, request_json: &str, avoid_json: Option<&str>) -> PyResult<String> {
    let r: Value = serde_json::from_str(request_json).map_err(err)?;
    let (g, me) = crate::wire::from_request(cat.clone(), pool.clone(), &r).map_err(err)?;
    let avoid: Vec<Cmd> = match avoid_json {
        Some(text) => {
            let v: Value = serde_json::from_str(text).map_err(err)?;
            v.as_array().into_iter().flatten().filter_map(|c| Cmd::from_json(c).ok()).collect()
        }
        None => vec![],
    };
    let cmd = py.detach(|| {
        let cmd = a.act(&g, me);
        if !avoid.contains(&cmd) {
            return cmd;
        }
        crate::policy::ranked(&g, me, 64).into_iter().map(|r| r.1).find(|c| !avoid.contains(c)).unwrap_or(cmd)
    });
    Ok(json!({"command": cmd.to_json()}).to_string())
}

/// A persistent native agent for live play.
#[pyclass]
struct Brain {
    cat: Arc<Catalog>,
    pool: Arc<Pool>,
    agent: Box<dyn Agent>,
}

#[pymethods]
impl Brain {
    /// Another player's decision: their public request (own hand = public
    /// miracles plus the cards the action revealed) and the command.
    fn observe(&mut self, py: Python<'_>, request_json: &str, command_json: &str) -> PyResult<()> {
        let r: Value = serde_json::from_str(request_json).map_err(err)?;
        let (before, actor) = crate::wire::from_request(self.cat.clone(), self.pool.clone(), &r).map_err(err)?;
        let cmd = Cmd::from_json(&serde_json::from_str(command_json).map_err(err)?).map_err(err)?;
        let a = &mut self.agent;
        py.detach(|| a.observe(&before, actor, &cmd));
        Ok(())
    }
    #[pyo3(signature = (request_json, avoid_json=None))]
    fn decide(&mut self, py: Python<'_>, request_json: &str, avoid_json: Option<&str>) -> PyResult<String> {
        decide_with(&self.cat, &self.pool, self.agent.as_mut(), py, request_json, avoid_json)
    }
}

/// A local match driven from Python (e.g. against the frozen legacy policy).
#[pyclass]
struct Match {
    g: Game,
    agents: HashMap<(usize, String), Box<dyn Agent>>,
}

#[pymethods]
impl Match {
    /// Wire id of the player whose decision is awaited.
    fn awaiting(&self) -> i64 {
        self.g.players[self.g.awaiting()].id
    }
    #[getter]
    fn over(&self) -> bool {
        self.g.over
    }
    #[getter]
    fn gf(&self) -> i32 {
        self.g.gf
    }
    fn winners(&self) -> Vec<i64> {
        self.g.winners().into_iter().map(|i| self.g.players[i].id).collect()
    }
    /// Assign a team (0 = solo) before play starts.
    fn set_team(&mut self, id: i64, team: i64) -> PyResult<()> {
        let p = self.g.index_of(id).map_err(|e| err(format!("{e:?}")))?;
        self.g.players[p].team = team;
        Ok(())
    }
    fn room_doc(&self) -> String {
        crate::wire::room_doc(&self.g).to_string()
    }
    fn request(&self, id: i64) -> PyResult<String> {
        let p = self.g.index_of(id).map_err(|e| err(format!("{e:?}")))?;
        Ok(crate::wire::request(&self.g, p).to_string())
    }
    /// Apply a wire command; returns an error string, or None.
    fn step(&mut self, id: i64, command_json: &str) -> PyResult<Option<String>> {
        let p = self.g.index_of(id).map_err(|e| err(format!("{e:?}")))?;
        let cmd = Cmd::from_json(&serde_json::from_str(command_json).map_err(err)?).map_err(err)?;
        for a in self.agents.values_mut() {
            a.observe(&self.g, p, &cmd);
        }
        Ok(self.g.step(p, &cmd).err().map(|e| format!("{e:?}")))
    }
    /// Let a native agent choose for player `id` (agents persist per seat).
    fn act(&mut self, py: Python<'_>, id: i64, agent: &str) -> PyResult<String> {
        let p = self.g.index_of(id).map_err(|e| err(format!("{e:?}")))?;
        let key = (p, agent.to_string());
        if !self.agents.contains_key(&key) {
            self.agents.insert(key.clone(), make_agent(agent).map_err(err)?);
        }
        let a = self.agents.get_mut(&key).unwrap();
        let g = &self.g;
        let cmd = py.detach(|| a.act(g, p));
        Ok(cmd.to_json().to_string())
    }
}

#[pymodule]
fn gfcore(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Core>()?;
    m.add_class::<Match>()?;
    m.add_class::<Brain>()?;
    Ok(())
}
