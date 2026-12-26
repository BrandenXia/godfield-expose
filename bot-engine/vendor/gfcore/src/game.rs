//! Rules engine. A typed port of the verified legacy engine (`legacy-final`),
//! keeping its exact RNG call order so legacy traces replay identically.
//! Unverified mechanics return `Error::Unsupported` instead of guessing.
//! A failed `step` may leave the state partially applied: discard it.
use crate::cards::{curse, Ab, Card, Cat, Catalog, Curses, Effect, Elem};
use crate::rng::Rng;
use crate::select::{append, mana, AtkInfo, Item, VIRTUAL};
use std::sync::Arc;

pub const CAPACITY: usize = 18;
pub const DISCARD: u16 = 1;
pub const SACRIFICE: u16 = 2;

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    Illegal(String),
    Unsupported(String),
}
pub type Res<T = ()> = Result<T, Error>;
fn illegal<T>(s: impl Into<String>) -> Res<T> {
    Err(Error::Illegal(s.into()))
}
fn unsupported<T>(s: impl Into<String>) -> Res<T> {
    Err(Error::Unsupported(s.into()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandCard {
    pub id: i32,
    pub model: u16,
    pub used: bool,
    /// Given while its owner was dreaming: may look false to the owner
    /// ("given artifacts look false by 50% chance"; live: has fakeModelId).
    pub dream: bool,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub id: i64,
    pub team: i64,
    pub hp: i32,
    pub mp: i32,
    pub cp: i32,
    pub curses: Curses,
    pub dead: bool,
    /// Guardian kind: 0 = none, else 1 + index into `Catalog::guardians`.
    pub guardian: u8,
    /// Mushroom Outbreak: turns left that the server plays at random.
    pub confused: u8,
    pub cards: Vec<HandCard>,
    pub debt: usize,
    pub next_id: i32,
}

impl Player {
    pub fn new(id: i64) -> Self {
        Self { id, team: 0, hp: 40, mp: 10, cp: 20, curses: 0, dead: false, guardian: 0, confused: 0, cards: vec![], debt: 0, next_id: 1 }
    }
    pub fn alive(&self) -> bool {
        !self.dead && self.hp > 0
    }
    pub fn has(&self, c: Curses) -> bool {
        self.curses & c != 0
    }
    pub fn capacity(&self) -> usize {
        self.cards.len() + self.debt
    }
    pub fn res(&self, r: Res3) -> i32 {
        match r {
            Res3::Hp => self.hp,
            Res3::Mp => self.mp,
            Res3::Cp => self.cp,
        }
    }
    /// Clamp to 0..=99; a negative remainder spills CP→MP→HP.
    pub fn change(&mut self, r: Res3, delta: i32) {
        let old = self.res(r);
        let new = (old + delta).clamp(0, 99);
        *match r {
            Res3::Hp => &mut self.hp,
            Res3::Mp => &mut self.mp,
            Res3::Cp => &mut self.cp,
        } = new;
        let rest = delta - (new - old);
        if rest < 0 {
            match r {
                Res3::Cp => self.change(Res3::Mp, rest),
                Res3::Mp => self.change(Res3::Hp, rest),
                Res3::Hp => {}
            }
        }
    }
    /// Add a curse; a disease while already diseased upgrades the stage.
    fn add_curse(&mut self, c: Curses) {
        if c & curse::DISEASES != 0 && self.curses & curse::DISEASES != 0 {
            self.upgrade();
        } else {
            self.curses |= c;
        }
    }
    /// Advance the disease stage; Heaven upgrades to death. Returns new stage.
    fn upgrade(&mut self) -> Option<Curses> {
        let d = self.curses & curse::DISEASES;
        if d == 0 {
            return None;
        }
        if d == curse::HEAVEN {
            self.hp = 0;
            return Some(0);
        }
        self.curses = (self.curses & !d) | (d << 1);
        Some(d << 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Res3 {
    Hp,
    Mp,
    Cp,
}

/// A queued attack (also counters, reflected returns and Buy offers).
#[derive(Clone, Debug)]
pub struct QAtk {
    pub from: usize,
    pub to: usize,
    pub models: Vec<u16>,
    pub atk: i32,
    pub cp: i32,
    pub mp: i32,
    /// Pending hit roll percentage; 0 when none or already rolled.
    pub hit: i32,
    /// Buy offer: the victim's removed card and its original index.
    pub offer: Option<(HandCard, usize)>,
    /// Precomputed public view (live requests carry the folded attack).
    pub info: Option<AtkInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// Ordered card ids (0 = virtual Discard/Sacrifice); empty = pray / take the hit.
    Use { ids: Vec<i32>, target: Option<i64>, exchange: Option<(i32, i32)> },
    Bought(bool),
}
impl Cmd {
    pub fn pass() -> Self {
        Cmd::Use { ids: vec![], target: None, exchange: None }
    }
}

/// Chance that a draw attempt during Apocalypse is a devil (repeats until a gift).
pub const DEVIL_CHANCE: f64 = 0.25;
/// Guardians (game reference): act after an enemy's turn with 25% chance and
/// leave with 10% chance when their owner is damaged.
pub const GUARDIAN_ACT: f64 = 0.25;
/// Ascension Bow's death shot hit rate ("75%ATK30 at Ascension").
pub const ASCENSION_HIT: i32 = 75;
pub const GUARDIAN_LEAVE: f64 = 0.10;
/// Under Dream about half of the cards a player sees in their own hand are
/// fakes of the same category (live: 9 of 18; trade cards never disguised).
pub const DREAM_FAKE_SHARE: f64 = 0.5;

/// Weighted gift distribution (and Apocalypse devils).
pub struct Pool {
    pub models: Vec<u16>,
    pub weights: Vec<f64>,
    total: f64,
    devils: Vec<u16>,
    devil_weights: Vec<f64>,
    devil_total: f64,
}
impl Pool {
    pub fn new(cat: &Catalog, models: Vec<u16>) -> Self {
        let weights: Vec<f64> = models.iter().map(|&m| cat.get(m).gift_rate.max(1.0)).collect();
        let devils: Vec<u16> = (0..cat.len() as u16).filter(|&i| cat.get(i).cat == Cat::Devil && cat.get(i).appearance > 0.0).collect();
        let devil_weights: Vec<f64> = devils.iter().map(|&i| cat.get(i).appearance).collect();
        Self { total: weights.iter().sum(), devil_total: devil_weights.iter().sum(), models, weights, devils, devil_weights }
    }
    /// Apocalypse devils with their probability given that a devil appears.
    pub fn devils(&self) -> impl Iterator<Item = (u16, f64)> + '_ {
        self.devils.iter().zip(&self.devil_weights).map(move |(&d, &w)| (d, w / self.devil_total))
    }
    fn pick(weights: &[f64], total: f64, roll: f64) -> usize {
        let roll = roll * total;
        let mut sum = 0.0;
        for (i, w) in weights.iter().enumerate().take(weights.len() - 1) {
            sum += w;
            if roll < sum {
                return i;
            }
        }
        weights.len() - 1
    }
    /// Every gift with its probability.
    pub fn gifts(&self) -> impl Iterator<Item = (u16, f64)> + '_ {
        self.models.iter().zip(&self.weights).map(move |(&m, &w)| (m, w / self.total))
    }
    pub fn sample(&self, rng: &mut Rng) -> u16 {
        self.models[Self::pick(&self.weights, self.total, rng.random())]
    }
}

#[derive(Clone)]
pub struct Game {
    pub cat: Arc<Catalog>,
    pub pool: Arc<Pool>,
    pub players: Vec<Player>,
    pub queue: Vec<QAtk>,
    pub turn: usize,
    pub gf: i32,
    pub tiebreak: Option<i32>,
    /// Guardians already acted after the current turn.
    pub guarded: bool,
    pub over: bool,
    pub updates: i64,
    pub rng: Rng,
    /// Arena luck bookkeeping (AIVAT-style control variate, `arena --luck`):
    /// when Some, every gift draw records (player, card, state just before
    /// the card is added). Agents never see it (the arena takes it out
    /// while they decide), so search clones do not record.
    pub luck: Option<Vec<(usize, u16, Box<Game>)>>,
}

impl Game {
    /// Fresh match: players 1..=n, 40/10/20, nine-card opening deals in seat order.
    pub fn new(cat: Arc<Catalog>, pool: Arc<Pool>, n: usize, seed: u64, tiebreak: Option<i32>) -> Res<Self> {
        if !(2..=9).contains(&n) {
            return illegal("Need two to nine players");
        }
        let mut g = Self::empty(cat, pool, (1..=n as i64).map(Player::new).collect(), seed, tiebreak);
        // The opening batch happens at GF 0; GF becomes 1 right after it
        // (verified), so a tiebreak at GF 1 starts devils on the first refill.
        g.gf = 0;
        if g.virtual_trade() == SACRIFICE {
            return unsupported("Apocalypse during automatic opening deal");
        }
        for p in 0..n {
            for _ in 0..9 {
                g.draw(p)?;
            }
        }
        g.gf = 1;
        Ok(g)
    }
    pub fn empty(cat: Arc<Catalog>, pool: Arc<Pool>, players: Vec<Player>, seed: u64, tiebreak: Option<i32>) -> Self {
        Self { cat, pool, players, queue: vec![], turn: 0, gf: 1, tiebreak, guarded: false, over: false, updates: 0, rng: Rng::seeded(seed), luck: None }
    }

    #[inline]
    pub fn card(&self, model: u16) -> &Card {
        self.cat.get(model)
    }
    pub fn index_of(&self, id: i64) -> Res<usize> {
        match self.players.iter().position(|p| p.id == id) {
            Some(i) => Ok(i),
            None => illegal("Choose a living player"),
        }
    }
    pub fn living(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.players.len()).filter(|&i| self.players[i].alive())
    }
    pub fn allied(&self, a: usize, b: usize) -> bool {
        a == b || (self.players[a].team != 0 && self.players[a].team == self.players[b].team)
    }
    pub fn enemies(&self, p: usize) -> Vec<usize> {
        self.living().filter(|&i| !self.allied(p, i)).collect()
    }
    /// Living enemies of `p` grouped by side (a team, or one teamless player
    /// each): the size of each side.
    pub fn enemy_sides(&self, p: usize) -> Vec<usize> {
        let mut sides: Vec<(i64, usize)> = vec![];
        for e in self.enemies(p) {
            let key = if self.players[e].team == 0 { -1 - e as i64 } else { self.players[e].team };
            match sides.iter_mut().find(|s| s.0 == key) {
                Some(s) => s.1 += 1,
                None => sides.push((key, 1)),
            }
        }
        sides.into_iter().map(|s| s.1).collect()
    }
    /// The virtual trade action: Discard, or Sacrifice once Apocalypse begins.
    pub fn virtual_trade(&self) -> u16 {
        if self.tiebreak.is_some_and(|t| self.gf >= t) {
            SACRIFICE
        } else {
            DISCARD
        }
    }
    /// Player whose decision the game is waiting on.
    pub fn awaiting(&self) -> usize {
        match self.queue.first() {
            Some(a) if a.offer.is_some() => a.from,
            Some(a) => a.to,
            None => self.turn,
        }
    }
    pub fn pending(&self) -> Option<AtkInfo> {
        let a = self.queue.first().filter(|a| a.offer.is_none())?;
        if let Some(info) = &a.info {
            return Some(info.clone());
        }
        Some(AtkInfo::fold(&self.cat, a.from, &a.models, a.atk, a.cp))
    }
    pub fn buy_offer(&self) -> Option<u16> {
        self.queue.first().and_then(|a| a.offer).map(|(c, _)| c.model)
    }

    /// Selectable cards: unperformed artifacts plus reusable performed miracles,
    /// and the virtual trade action on a turn.
    pub fn items(&self, p: usize, turn: bool) -> Vec<Item> {
        let mut items: Vec<Item> = self.players[p]
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                let m = self.card(c.model);
                m.valid && (!c.used || m.cat == Cat::Miracle)
            })
            .map(|(i, c)| Item { slot: i as u8, id: c.id, model: c.model, used: c.used })
            .collect();
        if turn {
            items.push(Item { slot: VIRTUAL, id: 0, model: self.virtual_trade(), used: false });
        }
        items
    }

    /// Dream's view of a hand (or, symmetrically, a guess at the truth behind
    /// a disguised view): each unused non-trade card given while dreaming
    /// becomes a random gift of the same category with probability
    /// `DREAM_FAKE_SHARE`. Callers apply it only while the owner dreams.
    pub fn disguise_hand(&mut self, p: usize, rng: &mut Rng) {
        for i in 0..self.players[p].cards.len() {
            let c = self.players[p].cards[i];
            let kind = self.card(c.model).cat;
            if !c.dream || c.used || kind == Cat::Trade || rng.random() >= DREAM_FAKE_SHARE {
                continue;
            }
            let picks: Vec<(u16, f64)> =
                self.pool.models.iter().zip(&self.pool.weights).filter(|(&m, _)| self.card(m).cat == kind).map(|(&m, &w)| (m, w)).collect();
            let total: f64 = picks.iter().map(|x| x.1).sum();
            let mut x = rng.random() * total;
            for (m, w) in &picks {
                if x < *w {
                    self.players[p].cards[i].model = *m;
                    break;
                }
                x -= w;
            }
        }
    }

    fn draw(&mut self, p: usize) -> Res {
        // Dream only disguises what its victim sees (search handles our own
        // view); the cards themselves are ordinary gifts.
        if self.virtual_trade() == SACRIFICE {
            let pool = self.pool.clone();
            if pool.devils.is_empty() {
                return unsupported("Apocalypse requires devil catalog");
            }
            // Each devil replaces an attempt, not the slot; repeat until a gift or death.
            while self.rng.random() < DEVIL_CHANCE {
                let model = pool.devils[Pool::pick(&pool.devil_weights, pool.devil_total, self.rng.random())];
                let m = self.card(model).clone();
                match m.ab {
                    Ab::DealDamage => {
                        self.damage(p, m.value, false)?;
                        self.resolve_deaths()?;
                        if self.players[p].dead {
                            self.players[p].debt = 0;
                            return Ok(());
                        }
                    }
                    Ab::RemoveSomething => {
                        let indices: Vec<usize> = (0..self.players[p].cards.len()).collect();
                        let mut picked = self.rng.sample_small(&indices, 2);
                        picked.sort_unstable_by(|a, b| b.cmp(a));
                        for i in picked {
                            self.players[p].cards.remove(i);
                        }
                    }
                    Ab::BoostSomething => {
                        let r = [Res3::Hp, Res3::Mp, Res3::Cp][self.rng.below(3)];
                        self.players[p].change(r, m.value);
                    }
                    _ => return unsupported(format!("Devil ability: {}", m.ab.name())),
                }
            }
        }
        let model = self.pool.sample(&mut self.rng);
        if let Some(mut log) = self.luck.take() {
            log.push((p, model, Box::new(self.clone())));
            self.luck = Some(log);
        }
        self.add_item(p, model);
        Ok(())
    }
    /// This state with `model` added to player `p`'s hand (luck accounting).
    pub fn with_gift(&self, p: usize, model: u16) -> Game {
        let mut g = self.clone();
        g.add_item(p, model);
        g
    }
    fn add_item(&mut self, p: usize, model: u16) {
        let pl = &mut self.players[p];
        let dream = pl.has(curse::DREAM);
        pl.cards.push(HandCard { id: pl.next_id, model, used: false, dream });
        pl.next_id += 1;
    }
    /// Acquisition by Sell, a purchase or Earth's drop. A full hand pushes
    /// out one owned card with equal chance, performed miracles included
    /// (developer's post).
    fn give(&mut self, p: usize, model: u16) -> Res {
        if self.players[p].capacity() >= CAPACITY {
            let n = self.players[p].cards.len();
            if n == 0 {
                return unsupported("Forced sell capacity with no owned artifacts");
            }
            let i = self.rng.below(n);
            self.players[p].cards.remove(i);
        }
        self.add_item(p, model);
        Ok(())
    }

    /// Validate an ordered id selection into item indices (client legality rules).
    fn select(&self, p: usize, ids: &[i32], attack: Option<&AtkInfo>) -> Res<(Vec<Item>, Vec<usize>)> {
        let items = self.items(p, attack.is_none());
        let dazzled = self.players[p].has(curse::FLASH);
        let mut seq = vec![];
        for &id in ids {
            let Some(pos) = items.iter().rposition(|it| it.id == id) else {
                return illegal(format!("Invalid ordered selection: {ids:?}"));
            };
            if !append(&seq, pos, &items, &self.cat, attack, dazzled) {
                return illegal(format!("Invalid ordered selection: {ids:?}"));
            }
            seq.push(pos);
        }
        if mana(&seq, &items, &self.cat) > self.players[p].mp {
            return illegal("Not enough MP");
        }
        if attack.is_none() {
            if seq.len() == 1 && matches!(self.card(items[seq[0]].model).ab, Ab::Discard | Ab::Sacrifice | Ab::Sell) {
                return illegal("This trade needs another artifact");
            }
            if seq.is_empty() && items.iter().any(|i| self.card(i.model).cat == Cat::Weapon) {
                return illegal("Cannot pray while holding weapons");
            }
        }
        let chosen = seq.iter().map(|&i| items[i]).collect();
        Ok((chosen, seq))
    }

    fn consume(&mut self, p: usize, sel: &[Item]) -> Res {
        let all: Vec<usize> = (0..sel.len()).collect();
        let cost = mana(&all, sel, &self.cat);
        self.players[p].change(Res3::Mp, -cost);
        let first = self.card(sel[0].model).ab;
        for (i, s) in sel.iter().enumerate() {
            if i == 0 && s.slot == VIRTUAL && matches!(first, Ab::Discard | Ab::Sacrifice) {
                continue;
            }
            let Some(pos) = self.players[p].cards.iter().position(|c| c.id == s.id) else {
                return illegal("Missing selected item");
            };
            let miracle = self.card(s.model).cat == Cat::Miracle;
            let pl = &mut self.players[p];
            if matches!(first, Ab::Discard | Ab::Sacrifice) {
                pl.cards.remove(pos);
                if first == Ab::Sacrifice {
                    pl.debt += 1;
                }
            } else if i > 0 && first == Ab::Sell {
                pl.cards.remove(pos);
            } else if miracle {
                if pl.capacity() < CAPACITY {
                    pl.debt += 1;
                }
                pl.cards[pos].used = true;
            } else {
                pl.cards.remove(pos);
                pl.debt += 1;
            }
        }
        Ok(())
    }

    /// Apply one decision by player index `actor`.
    pub fn step(&mut self, actor: usize, cmd: &Cmd) -> Res {
        if self.over {
            return illegal("Game is over");
        }
        if actor != self.awaiting() {
            return illegal("Not this player's decision");
        }
        if self.queue.first().is_some_and(|a| a.offer.is_some()) {
            let Cmd::Bought(b) = cmd else { return illegal("Purchase requires a bought boolean") };
            self.buy(actor, *b)?;
        } else {
            let Cmd::Use { ids, target, exchange } = cmd else { return illegal("Unexpected purchase answer") };
            let attack = self.pending();
            // A confused player's turn is played by the server, whatever it chose.
            let random;
            let (ids, target, exchange) = if attack.is_none() && self.players[actor].confused > 0 {
                self.players[actor].confused -= 1;
                random = self.confused_turn(actor);
                let Cmd::Use { ids, target, exchange } = &random else { unreachable!() };
                (ids, target, exchange)
            } else {
                (ids, target, exchange)
            };
            let (sel, _) = self.select(actor, ids, attack.as_ref())?;
            match attack {
                Some(a) => self.defend(actor, &sel, a)?,
                None => self.attack(actor, &sel, *target, *exchange)?,
            }
        }
        self.advance_queue()?;
        self.updates += 1;
        Ok(())
    }

    /// Live (three Mushroom Outbreak games): a confused turn uses one random
    /// usable card at a random living player (oneself included; a weapon can
    /// hit its owner), or Exchange with a random split. Approximation: a
    /// self-effect card aimed at someone else acts on its user.
    fn confused_turn(&mut self, p: usize) -> Cmd {
        let items = self.items(p, true);
        let pl = &self.players[p];
        let singles = crate::select::enumerate(&items, &self.cat, pl.mp, pl.has(curse::FLASH), None, 1, 64);
        if singles.is_empty() {
            return Cmd::pass();
        }
        let item = items[singles[self.rng.below(singles.len())][0]];
        let living: Vec<usize> = self.living().collect();
        let to = living[self.rng.below(living.len())];
        let exchange = (self.card(item.model).ab == Ab::Exchange).then(|| self.random_split(p));
        Cmd::Use { ids: vec![item.id], target: Some(self.players[to].id), exchange }
    }

    fn attack(&mut self, p: usize, sel: &[Item], target: Option<i64>, exchange: Option<(i32, i32)>) -> Res {
        if sel.is_empty() {
            if self.players[p].capacity() >= CAPACITY {
                let n = self.players[p].cards.len();
                if n == 0 {
                    return unsupported("Pray capacity with no owned artifacts");
                }
                let i = self.rng.below(n);
                self.players[p].cards.remove(i);
            }
            self.players[p].debt += 1;
            return Ok(());
        }
        let first = self.card(sel[0].model).clone();
        let ab = first.ab;
        let self_effect = matches!(
            ab,
            Ab::BoostHP
                | Ab::BoostMP
                | Ab::BoostCP
                | Ab::RemoveMildCurses
                | Ab::RemoveAllCurses
                | Ab::Exchange
                | Ab::Discard
                | Ab::Sacrifice
                | Ab::BoostHPOrDealDamage
                | Ab::BoostMPAndAddCurse
                | Ab::SetGuardian
        );
        if !attack_ability(ab) && !self_effect && ab != Ab::AddCurse && ab != Ab::Danger && ab != Ab::CallPhenomenon {
            return unsupported(format!("Attack ability: {}", ab.name()));
        }
        let mortar = |g: &Self, i: usize| g.players[i].cards.iter().find(|c| g.card(c.model).ab == Ab::AttractDanger).map(|c| g.card(c.model).value);

        for s in &sel[1..] {
            let a2 = self.card(s.model).ab;
            if !matches!(ab, Ab::Sell | Ab::Discard | Ab::Sacrifice) && !attack_ability(a2) {
                return unsupported(format!("Combination ability: {}", a2.name()));
            }
        }
        let original_mp = self.players[p].mp;
        // Tear and Herb without a target are used on oneself (legacy commands).
        let self_default = matches!(ab, Ab::BoostHPOrDealDamage | Ab::BoostMPAndAddCurse) && target.is_none();
        if first.targeted() && !self_default && !target.is_some_and(|t| self.living().any(|i| self.players[i].id == t)) {
            return illegal("Choose a living player");
        }
        self.consume(p, sel)?;
        if ab == Ab::AtkBy2xMP {
            self.players[p].mp = 0;
        }
        // Thump-thump Tear and Heaven Herb can be aimed at anyone (live): on
        // another player they are a non-damaging attack it may defend.
        if matches!(ab, Ab::BoostHPOrDealDamage | Ab::BoostMPAndAddCurse) {
            let to = match target {
                Some(t) => self.index_of(t)?,
                None => p,
            };
            if to != p {
                let models: Vec<u16> = sel.iter().map(|s| s.model).collect();
                self.queue.push(QAtk { from: p, to, models, atk: 0, cp: 0, mp: 0, hit: 0, offer: None, info: None });
                return Ok(());
            }
        }
        if self_effect {
            let pl = &mut self.players[p];
            match ab {
                Ab::BoostMPAndAddCurse => {
                    pl.change(Res3::Mp, first.value);
                    pl.add_curse(first.curse);
                }
                Ab::BoostHPOrDealDamage => {
                    if self.rng.random() < 0.5 {
                        self.players[p].change(Res3::Hp, first.value);
                    } else {
                        self.damage(p, first.value, false)?;
                    }
                }
                Ab::Discard | Ab::Sacrifice => {}
                Ab::SetGuardian => {
                    self.new_guardian(p);
                }
                Ab::Exchange => {
                    let (mp, cp) = exchange.unwrap_or((pl.mp, pl.cp));
                    let hp = pl.hp + pl.mp + pl.cp - mp - cp;
                    if [hp, mp, cp].iter().any(|n| !(0..=99).contains(n)) {
                        return illegal("Exchange resources out of bounds");
                    }
                    (pl.hp, pl.mp, pl.cp) = (hp, mp, cp);
                }
                Ab::RemoveMildCurses => pl.curses &= !curse::MILD,
                Ab::RemoveAllCurses => pl.curses = 0,
                Ab::BoostHP => pl.change(Res3::Hp, first.value),
                Ab::BoostMP => pl.change(Res3::Mp, first.value),
                _ => pl.change(Res3::Cp, first.value),
            }
            return Ok(());
        }
        if ab == Ab::CallPhenomenon {
            return self.phenomenon(p, sel[0].model);
        }
        if ab == Ab::Danger {
            // User-confirmed rules: a Dangerous Mortar holder attracts the
            // Pestle and takes the Mortar's 99 damage, undefendable. Otherwise
            // the Pestle strikes a random living player (the declared target is
            // ignored); striking its user, it deals its full power with no
            // defense (seen live: 30 at GF 2).
            // Several holders (unverified): one of them at random.
            let holders: Vec<(usize, i32)> = self.living().filter_map(|i| mortar(self, i).map(|v| (i, v))).collect();
            if !holders.is_empty() {
                let (holder, value) = holders[self.rng.below(holders.len())];
                return self.damage(holder, value, false);
            }
            let models: Vec<u16> = sel.iter().map(|s| s.model).collect();
            let living: Vec<usize> = self.living().collect();
            let to = living[self.rng.below(living.len())];
            if to == p {
                let power = AtkInfo::fold(&self.cat, p, &models, 0, 0).power;
                return self.damage(p, power, false);
            }
            self.queue.push(QAtk { from: p, to, models, atk: 0, cp: 0, mp: 0, hit: first.hit, offer: None, info: None });
            return Ok(());
        }
        let all = first.hit != 0 || sel.iter().any(|s| self.card(s.model).ab == Ab::AttackEveryEnemy);
        let targets = if all {
            self.enemies(p)
        } else {
            match target {
                Some(t) => vec![self.index_of(t)?],
                None => return illegal("Choose a living player"),
            }
        };
        // Fog: an artifact used on an enemy goes to a random other player,
        // allies included (lab 2v2: a fogged attack aimed at an enemy hit the
        // attacker's teammate; live 1v1: 13 fogged attacks, never self).
        let targets = if self.players[p].has(curse::FOG) && !all && targets.iter().all(|&t| !self.allied(p, t)) {
            let pool: Vec<usize> = self.living().filter(|&i| i != p).collect();
            vec![pool[self.rng.below(pool.len())]]
        } else {
            targets
        };
        let models: Vec<u16> = sel.iter().map(|s| s.model).collect();
        let atk = if ab == Ab::AtkBy2xMP {
            let all: Vec<usize> = (0..sel.len()).collect();
            2 * (original_mp - mana(&all, sel, &self.cat)).max(0)
        } else {
            0
        };
        for to in targets {
            for _ in 0..if ab == Ab::AttackTwice { 2 } else { 1 } {
                self.queue.push(QAtk { from: p, to, models: models.clone(), atk, cp: 0, mp: 0, hit: first.hit, offer: None, info: None });
            }
        }
        Ok(())
    }

    fn defend(&mut self, p: usize, sel: &[Item], a: AtkInfo) -> Res {
        for s in sel {
            let ab = self.card(s.model).ab;
            if !defense_ability(ab) {
                return unsupported(format!("Defense ability: {}", ab.name()));
            }
        }
        if !sel.is_empty() {
            self.consume(p, sel)?;
        }
        let mut raw = self.queue.remove(0);
        let mut elem = a.elem;
        let mut defense = 0;
        let mut effect = Effect::None;
        for (i, s) in sel.iter().enumerate() {
            let m = self.card(s.model);
            if m.ab == Ab::FilterAtkElement {
                elem = Elem::None;
            }
            let e = m.effect(a.cat, elem);
            if e != Effect::None {
                effect = e;
            }
            if !(m.ab == Ab::CutCost && i > 0 && self.card(sel[i - 1].model).cat == Cat::Miracle) {
                defense += m.def;
            }
        }
        let source = a.source;
        if matches!(effect, Effect::Reflect | Effect::Bounce) {
            let to = if effect == Effect::Reflect {
                source
            } else {
                let living: Vec<usize> = self.living().collect();
                living[self.rng.below(living.len())]
            };
            raw.from = p;
            raw.to = to;
            raw.hit = 0;
            let filtered = sel.first().is_some_and(|s| self.card(s.model).ab == Ab::FilterAtkElement);
            if filtered {
                raw.models.push(sel[0].model);
            }
            if let Some(info) = &mut raw.info {
                info.source = p;
                if filtered {
                    info.elem = Elem::None;
                }
            }
            self.queue.insert(0, raw);
            return Ok(());
        }
        if effect == Effect::Block {
            return Ok(());
        }
        let nominal = (a.power - defense).max(0);
        let mut damage = if a.damaging { nominal } else { 0 };
        if elem == Elem::Dark && damage > 0 {
            damage = self.players[p].hp.max(0);
        }
        if damage > 0 {
            self.damage(p, damage, elem == Elem::Dark)?;
            for &mid in &a.models {
                let m = self.card(mid);
                match m.ab {
                    Ab::AbsorbHP => self.players[source].change(Res3::Hp, nominal),
                    Ab::DealSameDamage => self.damage(source, nominal, false)?,
                    Ab::AddCurseOnDamage => {
                        let c = m.curse;
                        self.players[p].add_curse(c)
                    }
                    _ => {}
                }
            }
        } else if !a.damaging {
            if a.models.first().is_some_and(|&i| matches!(self.card(i).ab, Ab::Sell | Ab::Buy)) {
                self.trade(p, raw, &a)?;
            } else {
                for &mid in &a.models {
                    let m = self.card(mid).clone();
                    match m.ab {
                        Ab::CutCost => {}
                        Ab::AddCurse | Ab::CounterCurse => self.players[p].add_curse(m.curse),
                        Ab::CounterTakeCP => {
                            self.players[p].change(Res3::Cp, -a.cp);
                            self.players[source].change(Res3::Cp, a.cp);
                        }
                        Ab::RemoveItems => {
                            let eligible: Vec<usize> =
                                (0..self.players[p].cards.len()).filter(|&i| !self.players[p].cards[i].used).collect();
                            let picked = self.rng.sample3(&eligible);
                            let removed: Vec<HandCard> = picked.iter().map(|&i| self.players[p].cards[i]).collect();
                            for c in removed {
                                let i = self.players[p].cards.iter().position(|x| *x == c).unwrap();
                                self.players[p].cards.remove(i);
                            }
                        }
                        Ab::RemoveUsedMiracles => {
                            let cat = self.cat.clone();
                            let n = self.players[p].cards.iter().filter(|c| c.used && cat.get(c.model).cat == Cat::Miracle).count();
                            if n > 2 {
                                return unsupported("Soap selection from more than two performed miracles");
                            }
                            self.players[p].cards.retain(|c| !(c.used && cat.get(c.model).cat == Cat::Miracle));
                        }
                        Ab::BoostHPOrDealDamage => {
                            if self.rng.random() < 0.5 {
                                self.players[p].change(Res3::Hp, m.value);
                            } else {
                                self.damage(p, m.value, false)?;
                            }
                        }
                        Ab::BoostMPAndAddCurse => {
                            self.players[p].change(Res3::Mp, m.value);
                            self.players[p].add_curse(m.curse);
                        }
                        Ab::BoostCPToEnemy => self.players[p].change(Res3::Cp, m.value),
                        Ab::TakeCP => {
                            let x = self.players[p].cp.min(m.value);
                            self.players[p].change(Res3::Cp, -x);
                            self.players[source].change(Res3::Cp, x);
                        }
                        _ => return unsupported(format!("Non-damaging attack: {}", m.ab.name())),
                    }
                }
            }
        }
        if damage > 0 {
            self.resolve_deaths()?;
        }
        let mut counters = vec![];
        for s in sel {
            let m = self.card(s.model).clone();
            if damage > 0 && m.ab.is_counter() {
                let mut c = QAtk { from: p, to: source, models: vec![s.model], atk: 0, cp: 0, mp: 0, hit: 0, offer: None, info: None };
                match m.ab {
                    Ab::CounterAtk | Ab::Counter2xAtk => {
                        c.atk = nominal * if m.ab == Ab::Counter2xAtk { 2 } else { 1 };
                        c.hit = m.hit;
                    }
                    Ab::CounterCurse => {}
                    Ab::CounterTakeCP => c.cp = nominal,
                    _ => {
                        c.mp = 2 * nominal;
                        c.to = p;
                    }
                }
                counters.push(c);
            }
            if m.ab == Ab::SelfCurse {
                self.players[p].add_curse(m.curse);
            }
            if m.ab == Ab::SelfCurseAndRedraw {
                // Dreaming Hat (live trace): after the defense resolves, its
                // user is cursed with Dream and every remaining card, performed
                // miracles included, is replaced by a fresh gift; the cards spent
                // on the defense are refilled later as usual.
                self.players[p].add_curse(m.curse);
                let n = self.players[p].cards.len();
                self.players[p].cards.clear();
                for _ in 0..n {
                    // Ordinary draws, so in Apocalypse each may bring a devil
                    // ("a devil appears by 25% each time an artifact given").
                    self.draw(p)?;
                    if self.players[p].dead {
                        break;
                    }
                }
            }
        }
        self.queue.splice(0..0, counters);
        self.resolve_deaths()
    }

    fn trade(&mut self, p: usize, mut raw: QAtk, a: &AtkInfo) -> Res {
        let source = a.source;
        if self.card(a.models[0]).ab == Ab::Sell {
            let Some(&mid) = a.models.get(1) else { return illegal("Missing sell payload") };
            let price = self.card(mid).price;
            self.players[p].change(Res3::Cp, -price);
            self.players[source].change(Res3::Cp, price);
            self.give(p, mid)?;
        } else {
            let eligible: Vec<usize> = (0..self.players[p].cards.len()).filter(|&i| !self.players[p].cards[i].used).collect();
            if eligible.is_empty() {
                return Ok(());
            }
            let i = eligible[self.rng.below(eligible.len())];
            let offer = self.players[p].cards.remove(i);
            raw.offer = Some((offer, i));
            self.queue.insert(0, raw);
        }
        Ok(())
    }

    fn buy(&mut self, p: usize, bought: bool) -> Res {
        let a = self.queue.remove(0);
        let seller = a.to;
        let (item, index) = a.offer.expect("buy offer");
        let price = self.card(item.model).price;
        if bought && self.players[p].cp >= price {
            // A returned Buy (user): whoever reflected it buys from the original
            // user; having spent no Buy card, it simply gains the item.
            if self.players[p].debt > 0 {
                self.players[p].debt -= 1;
            }
            self.players[p].change(Res3::Cp, -price);
            self.players[seller].change(Res3::Cp, price);
            self.give(p, item.model)?;
        } else {
            if index > self.players[seller].cards.len() {
                return illegal("Invalid offer index");
            }
            self.players[seller].cards.insert(index, item);
        }
        Ok(())
    }

    fn damage(&mut self, p: usize, amount: i32, dark: bool) -> Res {
        if amount <= 0 {
            return Ok(());
        }
        let hp = self.players[p].hp;
        self.players[p].change(Res3::Hp, if dark { -hp } else { -amount });
        if self.players[p].guardian != 0 && self.rng.random() < GUARDIAN_LEAVE {
            self.players[p].guardian = 0;
        }
        Ok(())
    }

    fn resolve_deaths(&mut self) -> Res {
        for p in 0..self.players.len() {
            if self.players[p].hp > 0 || self.players[p].dead {
                continue;
            }
            let cat = self.cat.clone();
            let pl = &mut self.players[p];
            if let Some(i) = pl.cards.iter().position(|c| cat.get(c.model).ab == Ab::Revive) {
                let c = pl.cards.remove(i);
                pl.debt += 1;
                pl.change(Res3::Hp, cat.get(c.model).value);
            } else {
                pl.dead = true;
                // Ascension Bow ("75%ATK30 at Ascension"): like any percentage
                // attack it rolls against every enemy (user), who may defend.
                if let Some(bow) = pl.cards.iter().find(|c| cat.get(c.model).ab == Ab::AttackDyingly).map(|c| c.model) {
                    let value = cat.get(bow).value;
                    for e in 0..self.players.len() {
                        if e != p && !self.players[e].dead && self.players[e].hp > 0 && !self.allied(p, e) {
                            self.queue.push(QAtk { from: p, to: e, models: vec![bow], atk: value, cp: 0, mp: 0, hit: ASCENSION_HIT, offer: None, info: None });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn advance_queue(&mut self) -> Res {
        while let Some(a) = self.queue.first_mut() {
            let p = a.to;
            if self.players[p].dead {
                self.queue.remove(0);
                continue;
            }
            if a.models.first().is_some_and(|&m| self.cat.get(m).ab == Ab::CounterBoost2xMP) {
                let mp = a.mp;
                self.players[p].change(Res3::Mp, mp);
                self.queue.remove(0);
                continue;
            }
            let rate = std::mem::take(&mut a.hit);
            if rate != 0 {
                let hit = self.players[p].has(curse::DARKCLOUD) || self.rng.random() * 100.0 < rate as f64;
                if !hit {
                    self.queue.remove(0);
                    continue;
                }
            }
            return Ok(());
        }
        self.finish_turn()
    }

    /// After `cur`'s turn, each living guardian owner opposed to `cur` may
    /// attack it (live 1v1: hit-rate cards roll first, the others give the
    /// target a defense; the target in multiplayer is assumed to be `cur`).
    /// Returns whether an attack was queued.
    fn guardians_act(&mut self, cur: usize) -> Res<bool> {
        let mut queued = false;
        if self.players[cur].dead {
            return Ok(false);
        }
        for g in 0..self.players.len() {
            let kind = self.players[g].guardian;
            if kind == 0 || g == cur || self.players[g].dead || self.allied(g, cur) || self.rng.random() >= GUARDIAN_ACT {
                continue;
            }
            if self.cat.guardians.get(kind as usize - 1).is_some_and(|n| n == "earth") {
                queued |= self.earth_acts(g, cur)?;
                continue;
            }
            if self.cat.guardians.get(kind as usize - 1).is_some_and(|n| n == "moon") {
                queued |= self.moon_acts(g, cur, kind)?;
                continue;
            }
            let cards = self.cat.guardian_cards(kind);
            if cards.is_empty() {
                return unsupported("Unknown guardian");
            }
            let total: f64 = cards.iter().map(|c| c.1).sum();
            let mut x = self.rng.random() * total;
            let mut model = cards[cards.len() - 1].0;
            for (m, w) in &cards {
                if x < *w {
                    model = *m;
                    break;
                }
                x -= w;
            }
            let m = self.card(model).clone();
            match m.ab {
                // Neptune and Venus help their owner directly (live: Venus's
                // boostCP and Coin Scattering had no target).
                Ab::BoostHP => self.players[g].change(Res3::Hp, m.value),
                Ab::BoostMP => self.players[g].change(Res3::Mp, m.value),
                Ab::BoostCP => self.players[g].change(Res3::Cp, m.value),
                Ab::RemoveAllCurses => self.players[g].curses = 0,
                Ab::BoostCPOfEverybody => {
                    for i in 0..self.players.len() {
                        if !self.players[i].dead {
                            self.players[i].change(Res3::Cp, m.value);
                        }
                    }
                }
                // Attacks, curses, and Venus's Bribe/Fine aim at the enemy, who
                // may defend (live: Bribe gave the defender 5 CP).
                Ab::None | Ab::AddCurse | Ab::AddCurseOnDamage | Ab::AbsorbHP | Ab::CategoryWeapons | Ab::BoostCPToEnemy | Ab::TakeCP => {
                    self.queue.push(QAtk { from: g, to: cur, models: vec![model], atk: 0, cp: 0, mp: 0, hit: m.hit, offer: None, info: None });
                    queued = true;
                }
                _ => return unsupported(format!("Guardian action: {}", m.ab.name())),
            }
        }
        Ok(queued)
    }

    /// A uniformly random card among the simulable ones accepted by `keep`.
    fn guardian_pick(&mut self, keep: impl Fn(&Card) -> bool) -> u16 {
        let picks: Vec<u16> = self.pool.models.iter().copied().filter(|&m| keep(self.card(m))).collect();
        picks[self.rng.below(picks.len())]
    }
    /// Guardian Pot, <Release>: uniform over all kinds (358 live cases).
    fn new_guardian(&mut self, p: usize) {
        let n = self.cat.guardians.len().max(1);
        self.players[p].guardian = 1 + self.rng.below(n) as u8;
    }
    /// A random Exchange split (mp, cp) of `p`'s total, as the server makes.
    fn random_split(&mut self, p: usize) -> (i32, i32) {
        let pl = &self.players[p];
        let total = pl.hp + pl.mp + pl.cp;
        let hp = 1 + self.rng.below(total.clamp(1, 99) as usize) as i32;
        let lo = (total - hp - 99).max(0);
        let mp = lo + self.rng.below(((total - hp).min(99) - lo + 1).max(1) as usize) as i32;
        (mp, total - hp - mp)
    }
    /// A guardian's self-help card for its owner; false if `m` is not one.
    fn guardian_help(&mut self, g: usize, m: &Card) -> bool {
        let pl = &mut self.players[g];
        match m.ab {
            Ab::BoostHP => pl.change(Res3::Hp, m.value),
            Ab::BoostMP => pl.change(Res3::Mp, m.value),
            Ab::BoostCP => pl.change(Res3::Cp, m.value),
            Ab::RemoveMildCurses => pl.curses &= !curse::MILD,
            Ab::RemoveAllCurses => pl.curses = 0,
            Ab::SetGuardian => self.new_guardian(g),
            _ => return false,
        }
        true
    }

    /// Earth (developer's post; 81 live actions agree): draws one trade card,
    /// weapon, armor or sundry with equal chance - not by gift rate - and uses
    /// it if it can be used on its own (plus-ATK weapons included), else drops
    /// it into its owner's hand. Exchange splits at random (live); Sell brings
    /// its own goods (live, once). Unobserved, assumed to do nothing: Buy.
    fn earth_acts(&mut self, g: usize, cur: usize) -> Res<bool> {
        let model = self.guardian_pick(|c| matches!(c.cat, Cat::Trade | Cat::Weapon | Cat::Armor | Cat::Sundry));
        let m = self.card(model).clone();
        let attack = |models: Vec<u16>| QAtk { from: g, to: cur, models, atk: 0, cp: 0, mp: 0, hit: m.hit, offer: None, info: None };
        match (m.cat, m.ab) {
            (Cat::Trade, Ab::Exchange) => {
                let (mp, cp) = self.random_split(g);
                let pl = &mut self.players[g];
                (pl.hp, pl.mp, pl.cp) = (pl.hp + pl.mp + pl.cp - mp - cp, mp, cp);
            }
            (Cat::Trade, Ab::Sell) => {
                let goods = self.guardian_pick(|c| matches!(c.cat, Cat::Trade | Cat::Weapon | Cat::Armor | Cat::Sundry));
                self.queue.push(attack(vec![model, goods]));
                return Ok(true);
            }
            (Cat::Trade, _) => {}
            (Cat::Weapon, _) => {
                self.queue.push(attack(vec![model]));
                return Ok(true);
            }
            (Cat::Sundry, Ab::CallPhenomenon) => {
                let before = self.queue.len();
                self.phenomenon(g, model)?;
                return Ok(self.queue.len() > before);
            }
            (Cat::Sundry, _) if m.targeted() => {
                self.queue.push(attack(vec![model]));
                return Ok(true);
            }
            _ => {
                if m.cat == Cat::Armor || !self.guardian_help(g, &m) {
                    self.give(g, model)?;
                }
            }
        }
        Ok(false)
    }

    /// Moon (developer's post; 95 live actions agree): casts one miracle with
    /// equal chance, never <Wall> or <Turbulence>, without MP. Full Moon Blade
    /// comes along only with <Aura> and <Mirage>; everything else is cast on
    /// its own (<Meteor> and <Fireball> too).
    fn moon_acts(&mut self, g: usize, cur: usize, kind: u8) -> Res<bool> {
        let model = self.guardian_pick(|c| c.cat == Cat::Miracle && !matches!(c.ab, Ab::BlockWeapon | Ab::BounceMiracle));
        let m = self.card(model).clone();
        if self.guardian_help(g, &m) {
            return Ok(false);
        }
        let blade = self.cat.guardian_cards(kind).first().map(|c| c.0).filter(|_| matches!(m.ab, Ab::DoubleAtk | Ab::AttackEveryEnemy));
        let (models, hit) = match blade {
            Some(b) => (vec![b, model], 0),
            None => (vec![model], m.hit),
        };
        self.queue.push(QAtk { from: g, to: cur, models, atk: 0, cp: 0, mp: 0, hit, offer: None, info: None });
        Ok(true)
    }

    /// String of Fate calls a random phenomenon (user: picked at random;
    /// effects as below, lab traces for Solar Eclipse, Dense Fog).
    fn phenomenon(&mut self, p: usize, string: u16) -> Res {
        let all: Vec<u16> = (1..self.cat.len() as u16).filter(|&m| self.card(m).cat == Cat::Phenomenon).collect();
        if all.is_empty() {
            return unsupported("No phenomena in catalog");
        }
        let model = all[self.rng.below(all.len())];
        let m = self.card(model).clone();
        let living: Vec<usize> = self.living().collect();
        let attack = |to: usize| QAtk { from: p, to, models: vec![string, model], atk: 0, cp: 0, mp: 0, hit: m.hit, offer: None, info: None };
        match m.ab {
            // Afterglow (fever), Dense Fog (fog): everybody.
            Ab::SetCurseOfEverybody => living.iter().for_each(|&i| self.players[i].add_curse(m.curse)),
            // Tornado: everybody's HP becomes 1.
            Ab::SetHPOfEverybody => living.iter().for_each(|&i| self.players[i].hp = m.value),
            // Warm Current: HP to the player who pulled the string.
            Ab::BoostHP => self.players[p].change(Res3::Hp, m.value),
            // Gold Mountain: everybody's CP to a random player.
            Ab::CollectCPOfEverybody => {
                let total: i32 = living.iter().map(|&i| self.players[i].cp).sum();
                living.iter().for_each(|&i| self.players[i].cp = 0);
                let lucky = living[self.rng.below(living.len())];
                self.players[lucky].change(Res3::Cp, total);
            }
            // Solar Eclipse: everybody gets a random guardian.
            Ab::SetGuardianOfEverybody => {
                let n = self.cat.guardians.len().max(1);
                for &i in &living {
                    self.players[i].guardian = 1 + self.rng.below(n) as u8;
                }
            }
            // Mushroom Outbreak: everybody's next three turns are random (live).
            Ab::ConfuseEverybody => living.iter().for_each(|&i| self.players[i].confused = 3),
            // Gigantic Tub: attacks a random player.
            Ab::AttackSomebody => {
                let to = living[self.rng.below(living.len())];
                self.queue.push(attack(to));
            }
            // Black Hole: a percentage attack, rolled against every opponent.
            Ab::None if m.hit != 0 => {
                for e in self.enemies(p) {
                    self.queue.push(attack(e));
                }
            }
            // Magnetic Storm (user's best guess): everybody's unperformed cards
            // are shuffled among the players; hand sizes are kept.
            Ab::ShuffleItemsOfEverybody => {
                let cat = self.cat.clone();
                let movable = |c: &HandCard| !(c.used && cat.get(c.model).cat == Cat::Miracle);
                let mut models: Vec<u16> = living.iter().flat_map(|&i| self.players[i].cards.iter().filter(|c| movable(c)).map(|c| c.model).collect::<Vec<_>>()).collect();
                for i in (1..models.len()).rev() {
                    let j = self.rng.below(i + 1);
                    models.swap(i, j);
                }
                let mut it = models.into_iter();
                for &i in &living {
                    for c in self.players[i].cards.iter_mut() {
                        if movable(c) {
                            c.model = it.next().unwrap_or(c.model);
                        }
                    }
                }
            }
            _ => return unsupported(format!("Phenomenon: {}", m.name)),
        }
        self.resolve_deaths()
    }

    fn progression(&mut self, p: usize) -> Res<Option<Curses>> {
        let stage = self.players[p].upgrade();
        self.resolve_deaths()?;
        Ok(stage)
    }

    fn finish_turn(&mut self) -> Res {
        self.resolve_deaths()?;
        // Death shots (Ascension Bow) resolve before anything else ends the turn.
        if !self.queue.is_empty() {
            return self.advance_queue();
        }
        let cur = self.turn;
        // The disease tick and guardian actions happen once per turn, even when
        // their attacks send us back here after resolving.
        if !self.guarded {
            self.guarded = true;
            let d = self.players[cur].curses & curse::DISEASES;
            if d.count_ones() > 1 {
                return unsupported("Multiple simultaneous disease stages");
            }
            if d != 0 && !self.players[cur].dead {
                let mut disease = Some(d);
                if self.rng.random() < 0.05 {
                    disease = self.progression(cur)?.filter(|&s| s != 0);
                }
                match disease {
                    Some(curse::HEAVEN) => self.players[cur].change(Res3::Hp, 5),
                    Some(curse::COLD) => self.damage(cur, 1, false)?,
                    Some(curse::FEVER) => self.damage(cur, 2, false)?,
                    Some(_) => self.damage(cur, 5, false)?,
                    None => {}
                }
                self.resolve_deaths()?;
                if !self.queue.is_empty() {
                    return self.advance_queue();
                }
            }
            if self.guardians_act(cur)? {
                return self.advance_queue();
            }
        }
        if self.end_if_finished() {
            return Ok(());
        }
        for p in 0..self.players.len() {
            while !self.players[p].dead && self.players[p].debt > 0 {
                self.players[p].debt -= 1;
                self.draw(p)?;
                if self.players[p].dead && self.end_if_finished() {
                    return Ok(());
                }
            }
            self.players[p].debt = 0;
        }
        self.gf += 1;
        let n = self.players.len();
        for offset in 1..=n {
            let next = (cur + offset) % n;
            if !self.players[next].dead {
                self.turn = next;
                self.guarded = false;
                break;
            }
        }
        Ok(())
    }

    fn end_if_finished(&mut self) -> bool {
        let living: Vec<usize> = self.living().collect();
        let first = living.first().copied();
        if living.iter().all(|&i| first.is_some_and(|f| self.allied(f, i))) {
            self.over = true;
        }
        self.over
    }

    /// Winners (living players) once over.
    pub fn winners(&self) -> Vec<usize> {
        self.living().collect()
    }
}

fn attack_ability(a: Ab) -> bool {
    matches!(
        a,
        Ab::None
            | Ab::SetElement
            | Ab::DoubleAtk
            | Ab::CutCost
            | Ab::AttackTwice
            | Ab::AttackEveryEnemy
            | Ab::CategoryWeapons
            | Ab::AtkBy2xMP
            | Ab::BounceWeapon
            | Ab::ReflectWeapon
            | Ab::BlockWeapon
            | Ab::BounceMiracle
            | Ab::ReflectMiracle
            | Ab::BlockMiracle
            | Ab::AddCurseOnDamage
            | Ab::AbsorbHP
            | Ab::DealSameDamage
            | Ab::AttackDyingly
            | Ab::Sell
            | Ab::Buy
            | Ab::RemoveItems
            | Ab::RemoveUsedMiracles
    )
}
fn defense_ability(a: Ab) -> bool {
    matches!(
        a,
        Ab::None
            | Ab::CutCost
            | Ab::FilterAtkElement
            | Ab::ReflectAnything
            | Ab::BounceWeapon
            | Ab::ReflectWeapon
            | Ab::BlockWeapon
            | Ab::BounceMiracle
            | Ab::ReflectMiracle
            | Ab::BlockMiracle
            | Ab::CounterAtk
            | Ab::Counter2xAtk
            | Ab::CounterBoost2xMP
            | Ab::CounterTakeCP
            | Ab::CounterCurse
            | Ab::SelfCurse
            | Ab::SelfCurseAndRedraw
    )
}
