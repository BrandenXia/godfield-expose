//! One-ply heuristic policy: enumerate legal selections and score each with
//! hand-tuned utilities (a cleaned-up port of the legacy champion's terms).
//! Fair play: reads only the acting player's own hand and public state.
use crate::cards::{curse, Ab, Card, Cat, Catalog, Curses, Effect, Elem};
use crate::game::{Cmd, Game, Player, CAPACITY, DEVIL_CHANCE, SACRIFICE};
use crate::select::{enumerate, mana, AtkInfo, Item, VIRTUAL};

/// Tunable weights (defaults are the hand-tuned legacy values).
#[derive(Clone, Debug)]
pub struct Params {
    /// Defense assumed against neutral/dark and basic-element attacks.
    pub def_neutral: f64,
    pub def_elem: f64,
    /// Scale on non-light attack damage value.
    pub atk_scale: f64,
    pub card_base: f64,
    pub card_stat: f64,
    pub mana_cost: f64,
    pub reserve_low: f64,
    pub reserve_high: f64,
    pub pray: f64,
    pub growth: f64,
    pub twice: f64,
    pub cp_value: f64,
    /// Extra cost per DEF point of armor spent on a non-lethal hit.
    pub armor_keep: f64,
    /// Scale on the expected cost of devils drawn when cards are replenished
    /// during Apocalypse (0 = ignore devils).
    pub devil: f64,
    /// Bonus per card sacrificed (redrawn) during Apocalypse.
    pub sacrifice: f64,
    /// Offer alternative Exchange splits (all-in HP, keep MP, 20 MP) as
    /// extra candidates besides the heuristic's own split (0 = off).
    pub xsplits: f64,
    /// Scale on the value of a darkness attack (its assumed kill chance
    /// `1 - 5/(5+ATK)`, e.g. 50% at ATK 5; live darkness weapons kill ~16%, simulated ~17%).
    pub dark: f64,
}
impl Default for Params {
    fn default() -> Self {
        Self {
            def_neutral: 5.0,
            def_elem: 2.0,
            atk_scale: 0.8,
            card_base: 0.3,
            card_stat: 0.12,
            mana_cost: 0.65,
            reserve_low: 1.5,
            reserve_high: 0.5,
            pray: 3.0,
            growth: 2.0,
            twice: 1.65,
            cp_value: 0.55,
            armor_keep: 0.0,
            devil: 1.0,
            sacrifice: 0.0,
            xsplits: 0.0,
            dark: 1.0,
        }
    }
}
impl Params {
    /// Parse `key=value,...` overrides.
    pub fn parse(spec: &str) -> Result<Self, String> {
        let mut p = Self::default();
        for kv in spec.split(',').filter(|s| !s.is_empty()) {
            let (k, v) = kv.split_once('=').ok_or(format!("bad option {kv}"))?;
            p.set(k, v.parse().map_err(|_| format!("bad value {kv}"))?)?;
        }
        Ok(p)
    }
    pub fn set(&mut self, key: &str, x: f64) -> Result<(), String> {
        *match key {
            "def_neutral" => &mut self.def_neutral,
            "def_elem" => &mut self.def_elem,
            "atk_scale" => &mut self.atk_scale,
            "card_base" => &mut self.card_base,
            "card_stat" => &mut self.card_stat,
            "mana_cost" => &mut self.mana_cost,
            "reserve_low" => &mut self.reserve_low,
            "reserve_high" => &mut self.reserve_high,
            "pray" => &mut self.pray,
            "growth" => &mut self.growth,
            "twice" => &mut self.twice,
            "cp_value" => &mut self.cp_value,
            "armor_keep" => &mut self.armor_keep,
            "devil" => &mut self.devil,
            "sacrifice" => &mut self.sacrifice,
            "xsplits" => &mut self.xsplits,
            "dark" => &mut self.dark,
            _ => return Err(format!("unknown option {key}")),
        } = x;
        Ok(())
    }
}
static DEFAULT_PARAMS: std::sync::OnceLock<Params> = std::sync::OnceLock::new();
fn default_params() -> &'static Params {
    DEFAULT_PARAMS.get_or_init(Params::default)
}

/// A scored option; converted to a wire command only when selected.
#[derive(Clone, Debug)]
pub struct Scored {
    pub score: f64,
    pub seq: Vec<usize>,
    pub target: Option<i64>,
    pub exchange: Option<(i32, i32)>,
    pub bought: Option<bool>,
    pub kind: &'static str,
}
impl Scored {
    fn new(score: f64, seq: Vec<usize>, kind: &'static str) -> Self {
        Self { score, seq, target: None, exchange: None, bought: None, kind }
    }
}

/// HP change value with a survival cliff; weights depend on current HP band.
pub fn health(hp: i32, delta: i32) -> f64 {
    if delta < 0 && hp + delta <= 0 {
        return (-1000 - hp.min(-delta)) as f64;
    }
    let effective = (-hp).max((99 - hp).min(delta));
    effective as f64 * band(hp)
}
fn band(hp: i32) -> f64 {
    if hp < 15 {
        2.4
    } else if hp < 30 {
        1.5
    } else {
        1.0
    }
}
/// Piecewise-linear HP utility (same bands, but path independent).
pub fn hp_utility(hp: i32) -> f64 {
    2.4 * hp.min(15) as f64 + 1.5 * (hp - 15).clamp(0, 15) as f64 + (hp - 30).max(0) as f64
}
fn mp_utility(mp: i32, reserve: i32) -> f64 {
    1.25 * mp.min(reserve) as f64 + 0.1 * (mp - reserve).max(0) as f64
}

pub fn card_value(m: &Card, hp: i32, w: &Params) -> f64 {
    let mut v = w.card_base + w.card_stat * m.atk.max(m.def) as f64;
    match m.ab {
        Ab::ReflectAnything | Ab::FilterAtkElement => v += 5.0,
        Ab::Revive => v += 18.0,
        // Dangerous Mortar: any Pestle kills its holder; worth selling away.
        Ab::AttractDanger => v -= 10.0,
        Ab::BoostHP => v += 0.2 * m.value as f64 * if hp < 25 { 2.0 } else { 1.0 },
        _ if m.is_shield() => v += 3.0,
        _ => {}
    }
    if m.elem == Elem::Light {
        v += 1.5;
    }
    v
}

fn curse_weight(c: Curses) -> i32 {
    curse::ALL
        .iter()
        .filter(|(b, _)| c & b != 0)
        .map(|(b, _)| match *b {
            curse::COLD => 5,
            curse::FEVER => 9,
            curse::HELL => 20,
            curse::HEAVEN => -8,
            curse::FOG => 4,
            curse::FLASH => 7,
            curse::DREAM => 5,
            _ => 8, // dark cloud
        })
        .sum()
}

/// Harm (positive = bad for `p`) of adding curses, including disease upgrades.
fn curse_value(p: &Player, added: impl Iterator<Item = Curses>) -> f64 {
    let mut cs = p.curses;
    let mut hp = p.hp;
    for c in added {
        if c == 0 {
            continue;
        }
        let d = cs & curse::DISEASES;
        if c & curse::DISEASES != 0 && d != 0 {
            if d == curse::HEAVEN {
                hp = 0;
            } else {
                cs = (cs & !d) | (d << 1);
            }
            continue;
        }
        cs |= c;
    }
    (curse_weight(cs) - curse_weight(p.curses)) as f64 - health(p.hp, hp - p.hp)
}

struct Outcome {
    damage: i32,
    defense: i32,
    effect: Effect,
}
fn resolve(cat: &Catalog, a: &AtkInfo, seq: &[usize], items: &[Item], hp: i32) -> Outcome {
    let mut elem = a.elem;
    let (mut defense, mut effect) = (0, Effect::None);
    for (n, &i) in seq.iter().enumerate() {
        let m = cat.get(items[i].model);
        if m.ab == Ab::FilterAtkElement {
            elem = Elem::None;
        }
        let e = m.effect(a.cat, elem);
        if e != Effect::None {
            effect = e;
        }
        if !(m.ab == Ab::CutCost && n > 0 && cat.get(items[seq[n - 1]].model).cat == Cat::Miracle) {
            defense += m.def;
        }
    }
    let mut damage = if a.damaging && effect == Effect::None { (a.power - defense).max(0) } else { 0 };
    if elem == Elem::Dark && damage > 0 {
        damage = hp;
    }
    Outcome { damage, defense, effect }
}

/// Public view of the decision, built once per decision.
pub struct Ctx<'a> {
    pub g: &'a Game,
    pub cat: &'a Catalog,
    pub me: usize,
    pub items: Vec<Item>,
    pub enemies: Vec<usize>,
    apocalypse: bool,
    duel: bool,
    w: &'a Params,
}

impl<'a> Ctx<'a> {
    pub fn new(g: &'a Game, me: usize, w: &'a Params) -> Self {
        let turn = g.pending().is_none() && g.buy_offer().is_none();
        Self {
            g,
            cat: &g.cat,
            me,
            items: g.items(me, turn),
            enemies: g.enemies(me),
            apocalypse: g.virtual_trade() == SACRIFICE,
            // One living enemy and no living ally (dead seats are not public in requests).
            duel: g.enemies(me).len() == 1 && g.living().all(|p| p == me || !g.allied(me, p)),
            w,
        }
    }
    fn p(&self) -> &Player {
        &self.g.players[self.me]
    }
    fn m(&self, i: usize) -> &Card {
        self.cat.get(self.items[i].model)
    }
    fn models<'s>(&'s self, seq: &'s [usize]) -> impl Iterator<Item = &'s Card> + 's {
        seq.iter().map(move |&i| self.m(i))
    }
    pub fn cmd(&self, o: &Scored) -> Cmd {
        match o.bought {
            Some(b) => Cmd::Bought(b),
            None => Cmd::Use { ids: o.seq.iter().map(|&i| self.items[i].id).collect(), target: o.target, exchange: o.exchange },
        }
    }
    fn expense(&self, seq: &[usize]) -> f64 {
        let hp = self.p().hp;
        self.models(seq).filter(|m| m.cat != Cat::Miracle).map(|m| card_value(m, hp, self.w)).sum::<f64>()
            + mana(seq, &self.items, self.cat) as f64 * self.w.mana_cost
    }
    /// MP worth keeping: the dearest owned miracle (20 with Absorption in a duel).
    fn mana_reserve(&self) -> i32 {
        let p = self.p();
        let base = p.cards.iter().map(|c| self.cat.get(c.model)).filter(|m| m.cat == Cat::Miracle).map(|m| m.cost).max().unwrap_or(0);
        if self.duel && !self.apocalypse && p.cards.iter().any(|c| self.cat.get(c.model).ab == Ab::AbsorbHP && self.cat.get(c.model).cat == Cat::Miracle) {
            base.max(20)
        } else {
            base
        }
    }
    fn revive_outside(&self, seq: &[usize]) -> Option<&Card> {
        self.p()
            .cards
            .iter()
            .filter(|c| !seq.iter().any(|&j| self.items[j].id == c.id))
            .map(|c| self.cat.get(c.model))
            .find(|m| m.ab == Ab::Revive)
    }
    fn declared(&self, seq: &[usize]) -> AtkInfo {
        let models: Vec<u16> = seq.iter().map(|&i| self.items[i].model).collect();
        let first = self.m(seq[0]);
        let wire = if first.ab == Ab::AtkBy2xMP { 2 * (self.p().mp - mana(seq, &self.items, self.cat)).max(0) } else { 0 };
        AtkInfo::fold(self.cat, self.me, &models, wire, 0)
    }

    pub fn options(&self) -> Vec<Scored> {
        if let Some(model) = self.g.buy_offer() {
            let m = self.cat.get(model);
            let utility = m.atk.max(m.def) + if m.ab == Ab::BoostHP { m.value } else { 0 };
            let affordable = m.price <= self.p().cp;
            let gain = if affordable { utility as f64 - m.price as f64 * 1.2 } else { -1.0 };
            return vec![
                Scored { bought: Some(true), ..Scored::new(gain, vec![], "buy") },
                Scored { bought: Some(false), ..Scored::new(0.0, vec![], "no_buy") },
            ];
        }
        match self.g.pending() {
            Some(a) => self.defenses(&a),
            None => self.turns(),
        }
    }

    fn defenses(&self, a: &AtkInfo) -> Vec<Scored> {
        let p = self.p();
        let dazzled = p.has(curse::FLASH);
        let mut choices = vec![vec![]];
        choices.extend(enumerate(&self.items, self.cat, p.mp, dazzled, Some(a), 4, 128));
        if a.damaging && self.items.len() > 4 && choices.iter().all(|s| resolve(self.cat, a, s, &self.items, p.hp).damage >= p.hp) {
            choices.extend(enumerate(&self.items, self.cat, p.mp, dazzled, Some(a), self.items.len(), 32));
        }
        choices
            .into_iter()
            .map(|seq| {
                let kind = if seq.is_empty() { "take_hit" } else { "defend" };
                Scored::new(self.defense_score(a, &seq), seq, kind)
            })
            .collect()
    }

    fn defense_score(&self, a: &AtkInfo, seq: &[usize]) -> f64 {
        let p = self.p();
        let cat = self.cat;
        let am: Vec<&Card> = a.models.iter().map(|&m| cat.get(m)).collect();
        let out = resolve(cat, a, seq, &self.items, p.hp);
        let nominal = if out.damage > 0 { (a.power - out.defense).max(0) } else { 0 };
        let mut after = (p.hp - out.damage).max(0);
        let (mut extra, mut resource_loss) = (0.0, 0.0);
        if out.damage > 0 && a.source == self.me {
            for m in &am {
                match m.ab {
                    Ab::AbsorbHP => after = (after + nominal).min(99),
                    Ab::DealSameDamage => after = (after - nominal).max(0),
                    _ => {}
                }
            }
        }
        if !a.damaging && out.effect == Effect::None {
            for m in &am {
                match m.ab {
                    Ab::AddCurse | Ab::CounterCurse => extra -= curse_value(p, std::iter::once(m.curse)),
                    Ab::RemoveItems => extra -= 11.0,
                    _ => {}
                }
            }
            if let Some(first) = am.first().filter(|m| matches!(m.ab, Ab::Sell | Ab::CounterTakeCP)) {
                let offered = if first.ab == Ab::Sell { am.get(1) } else { None };
                let price = if first.ab == Ab::Sell { offered.map_or(0, |m| m.price) } else { a.cp };
                let cp = p.cp.min(price);
                let mp = (p.mp - mana(seq, &self.items, cat)).max(0).min(price - cp);
                after = (after - (price - cp - mp)).max(0);
                resource_loss = cp as f64 * 0.55 + mp as f64 * 0.65;
                if let Some(m) = offered {
                    extra += 0.12 * m.atk.max(m.def) as f64;
                }
            }
        }
        if after <= 0 {
            if let Some(m) = self.revive_outside(seq) {
                after = m.value.min(99);
                extra -= card_value(m, p.hp, self.w);
            }
        }
        let mut value = health(p.hp, after - p.hp) - self.expense(seq) - resource_loss + extra;
        value -= self.devil_cost(self.draws(seq), after);
        if self.w.armor_keep > 0.0 && a.damaging && (p.hp - (a.power - out.defense).max(0)) > 0 {
            let spent: i32 = self.models(seq).filter(|m| m.cat == Cat::Armor).map(|m| m.def).sum();
            value -= self.w.armor_keep * spent as f64;
        }
        match out.effect {
            Effect::Reflect if a.source != self.me => {
                value += a.power.min(15) as f64 * 0.6;
                if am.first().is_some_and(|m| m.ab == Ab::Sell) && am.len() > 1 {
                    value += am[1].price as f64 * 0.55;
                }
            }
            Effect::Bounce => value += a.power.min(15) as f64 * 0.25,
            _ => {}
        }
        if out.damage > 0 {
            value -= curse_value(p, am.iter().filter(|m| m.ab == Ab::AddCurseOnDamage).map(|m| m.curse));
        }
        for m in self.models(seq) {
            if matches!(m.ab, Ab::SelfCurse | Ab::SelfCurseAndRedraw) {
                value -= curse_value(p, std::iter::once(m.curse));
            }
            if nominal > 0 && after > 0 {
                match m.ab {
                    Ab::Counter2xAtk => value += nominal as f64 * 1.2,
                    Ab::CounterAtk => value += nominal as f64 * 0.6,
                    Ab::CounterBoost2xMP => value += (99 - p.mp).min(2 * nominal) as f64 * 0.4,
                    _ => {}
                }
            }
        }
        value
    }

    fn attack_value(&self, a: &AtkInfo, seq: &[usize], enemy: &Player) -> f64 {
        if !a.damaging {
            return 0.0;
        }
        let me = self.p();
        let assumed_def = match a.elem {
            Elem::Light => 0,
            Elem::Fire | Elem::Water | Elem::Wood | Elem::Stone => 2,
            _ => 5,
        };
        let assumed = match assumed_def {
            0 => 0.0,
            2 => self.w.def_elem,
            _ => self.w.def_neutral,
        };
        let damage = (a.power as f64 - assumed).max(0.0).round() as i32;
        let mut v = if a.elem == Elem::Dark {
            if a.power != 0 {
                (1.0 - 5.0 / (5 + a.power) as f64) * (80 + enemy.hp) as f64 * self.w.dark
            } else {
                0.0
            }
        } else {
            -health(enemy.hp, -damage) * if a.elem != Elem::Light { self.w.atk_scale } else { 1.0 }
        };
        let first = self.m(seq[0]);
        let rate = if enemy.has(curse::DARKCLOUD) || first.hit == 0 { 100.0 } else { first.hit as f64 } / 100.0;
        v *= rate;
        if first.ab == Ab::AttackTwice {
            v *= self.w.twice;
        }
        if self.models(seq).any(|m| m.ab == Ab::AbsorbHP) {
            v += health(me.hp, damage) * rate * if a.elem == Elem::Light { 1.0 } else { 0.6 };
        }
        if first.ab == Ab::DealSameDamage {
            v += health(me.hp, -damage);
        }
        if damage > 0 {
            v += curse_value(enemy, self.models(seq).filter(|m| m.ab == Ab::AddCurseOnDamage).map(|m| m.curse)) * rate;
        }
        v
    }

    /// Opportunity cost of spending ready numeric defense on a turn.
    fn defense_reserve_loss(&self, seq: &[usize]) -> f64 {
        let p = self.p();
        let transfer = self.m(seq[0]).ab.free_action();
        let ready = |i: &Item| {
            let m = self.cat.get(i.model);
            i.slot != VIRTUAL && (m.cat != Cat::Miracle || m.cost <= p.mp)
        };
        let total: i32 = self.items.iter().filter(|i| ready(i)).map(|i| self.cat.get(i.model).def.max(0)).sum();
        let remaining: i32 = self
            .items
            .iter()
            .filter(|i| ready(i))
            .filter(|i| !seq.iter().any(|&j| self.items[j].id == i.id && (self.cat.get(self.items[j].model).cat != Cat::Miracle || transfer)))
            .map(|i| self.cat.get(i.model).def.max(0))
            .sum();
        (total.min(12) - remaining.min(12)) as f64 * if p.hp < 30 { self.w.reserve_low } else { self.w.reserve_high }
    }

    fn cure_value(&self, first: &Card, seq: &[usize]) -> f64 {
        let p = self.p();
        let mut v: f64 = curse::ALL
            .iter()
            .filter(|(b, _)| p.curses & b != 0 && (first.ab == Ab::RemoveAllCurses || curse::MILD & b != 0))
            .map(|(b, _)| curse_weight(*b).max(0) as f64)
            .sum();
        let stage = p.curses & curse::DISEASES;
        if stage != 0 && (first.ab == Ab::RemoveAllCurses || stage & (curse::COLD | curse::FEVER) != 0) {
            let amulet = self.revive_outside(seq);
            let branch = |s: Curses| {
                let delta = match s {
                    curse::COLD => -1,
                    curse::FEVER => -2,
                    curse::HELL => -5,
                    curse::HEAVEN => 5,
                    _ => -p.hp,
                };
                let mut after = (p.hp + delta).clamp(0, 99);
                let mut cost = 0.0;
                if after == 0 {
                    if let Some(m) = amulet {
                        after = m.value.min(99);
                        cost = card_value(m, p.hp, self.w);
                    }
                }
                health(p.hp, after - p.hp) - cost
            };
            let next = if stage == curse::HEAVEN { 0 } else { stage << 1 };
            let harm = -(0.95 * branch(stage) + 0.05 * branch(next));
            v += (harm - curse_weight(stage).max(0) as f64).max(0.0);
        }
        v
    }

    fn turn_score(&self, seq: &[usize], enemy: &Player) -> f64 {
        let p = self.p();
        let first = self.m(seq[0]);
        let a = self.declared(seq);
        let mut v = if first.hit != 0 || self.models(seq).any(|m| m.ab == Ab::AttackEveryEnemy) {
            self.enemies.iter().map(|&e| self.attack_value(&a, seq, &self.g.players[e])).sum()
        } else {
            self.attack_value(&a, seq, enemy)
        };
        match first.ab {
            Ab::BoostHP => v += health(p.hp, first.value),
            Ab::BoostMP | Ab::BoostMPAndAddCurse => {
                let reserve = self.mana_reserve();
                v += mp_utility((p.mp + first.value).min(99), reserve) - mp_utility(p.mp, reserve);
                if first.ab == Ab::BoostMPAndAddCurse {
                    v -= 8.0;
                }
            }
            Ab::BoostCP => v += (99 - p.cp).min(first.value) as f64 * self.w.cp_value,
            Ab::RemoveMildCurses | Ab::RemoveAllCurses => v += self.cure_value(first, seq),
            Ab::AddCurse => v += curse_value(enemy, std::iter::once(first.curse)),
            Ab::SetGuardian if p.guardian == 0 => v += 10.0,
            Ab::RemoveItems => v += 11.0,
            Ab::RemoveUsedMiracles => v += 3.0,
            Ab::Sell => {
                let offered = self.m(seq[1]);
                let cp = enemy.cp.min(offered.price);
                let mp = enemy.mp.min(offered.price - cp);
                let hp = enemy.hp.min(offered.price - cp - mp);
                v += (99 - p.cp).min(offered.price) as f64 * 0.55 * 0.8;
                v += 0.8 * (-health(enemy.hp, -hp) + mp as f64 * 0.65 + cp as f64 * 0.55);
                v -= 6.0 + 0.12 * offered.atk.max(offered.def) as f64;
            }
            Ab::Sacrifice => v += self.w.sacrifice * (seq.len() - 1) as f64,
            Ab::Discard => v -= 15.0,
            Ab::AtkBy2xMP => v -= p.mp as f64 * 0.65,
            Ab::CallPhenomenon | Ab::BoostHPOrDealDamage => v -= 8.0,
            _ => {}
        }
        v -= self.expense(seq);
        v -= self.defense_reserve_loss(seq);
        if !self.apocalypse && !first.ab.free_action() {
            let casts = self.models(seq).filter(|m| m.cat == Cat::Miracle).count();
            v += self.w.growth * casts.min(CAPACITY.saturating_sub(p.cards.len())) as f64;
        }
        v
    }

    /// Best HP/MP/CP redistribution; marginal utilities strictly decrease.
    fn exchange(&self, seq: &[usize]) -> Option<(f64, i32, i32)> {
        let p = self.p();
        let total = p.hp + p.mp + p.cp;
        if !(1..=297).contains(&total) {
            return None;
        }
        let reserve = self.mana_reserve();
        let mut hp = total.min(30);
        let mut mp = (total - hp).min(reserve.clamp(0, 99));
        hp += (total - hp - mp).min(99 - hp);
        let cp = (total - hp - mp).min(99);
        mp += total - hp - mp - cp;
        if (hp, mp, cp) == (p.hp, p.mp, p.cp) {
            return None;
        }
        let u = |h, m, c: i32| hp_utility(h) + mp_utility(m, reserve) + self.w.cp_value * c as f64;
        let score = u(hp, mp, cp) - u(p.hp, p.mp, p.cp) - self.expense(seq);
        (score > 0.0).then_some((score, mp, cp))
    }

    /// Alternative Exchange splits for search to compare: everything into HP,
    /// keep the current MP, keep 20 MP (CP takes what HP and MP leave).
    fn exchange_variants(&self, seq: &[usize]) -> Vec<(f64, i32, i32)> {
        let p = self.p();
        let total = p.hp + p.mp + p.cp;
        let reserve = self.mana_reserve();
        let u = |h, m, c: i32| hp_utility(h) + mp_utility(m, reserve) + self.w.cp_value * c as f64;
        let mut out = vec![];
        for keep_mp in [0, p.mp, 20] {
            let mp = keep_mp.min(total).min(99);
            let hp = (total - mp).min(99);
            let cp = (total - hp - mp).min(99);
            if hp + mp + cp != total || hp < 1 || (hp, mp, cp) == (p.hp, p.mp, p.cp) {
                continue;
            }
            out.push((u(hp, mp, cp) - u(p.hp, p.mp, p.cp) - self.expense(seq), mp, cp));
        }
        out
    }

    fn turns(&self) -> Vec<Scored> {
        let mut out = vec![];
        if self.enemies.is_empty() {
            return vec![Scored::new(0.0, vec![], "pray")];
        }
        let p = self.p();
        for seq in enumerate(&self.items, self.cat, p.mp, p.has(curse::FLASH), None, 4, 128) {
            let first = self.m(seq[0]);
            if first.ab == Ab::Exchange {
                if let Some((score, mp, cp)) = self.exchange(&seq) {
                    out.push(Scored { exchange: Some((mp, cp)), ..Scored::new(score, seq.clone(), "exchange") });
                }
                if self.w.xsplits > 0.0 {
                    for (score, mp, cp) in self.exchange_variants(&seq) {
                        out.push(Scored { exchange: Some((mp, cp)), ..Scored::new(score, seq.clone(), "exchange") });
                    }
                }
                continue;
            }
            // Thump-thump Tear / Heaven Herb: on ourselves (scored as before) or
            // aimed at an enemy (live: a defendable non-damaging attack).
            if matches!(first.ab, Ab::BoostHPOrDealDamage | Ab::BoostMPAndAddCurse) {
                let own = self.turn_score(&seq, &self.g.players[self.enemies[0]]);
                out.push(Scored { target: Some(p.id), ..Scored::new(own, seq.clone(), kind_of(first)) });
                for &e in &self.enemies {
                    let enemy = &self.g.players[e];
                    let mut v = -self.expense(&seq);
                    if first.ab == Ab::BoostHPOrDealDamage {
                        v += 0.5 * (-health(enemy.hp, -first.value)) + 0.5 * (-health(enemy.hp, first.value));
                    } else {
                        v += curse_value(enemy, std::iter::once(first.curse)) - (99 - enemy.mp).min(first.value) as f64 * self.w.mana_cost;
                    }
                    out.push(Scored { target: Some(enemy.id), ..Scored::new(v, seq.clone(), kind_of(first)) });
                }
                continue;
            }
            let targets = if first.targeted() { self.enemies.len() } else { 1 };
            // A Dangerous Pestle strikes a random living player (live: it hit
            // our own bot for 30), unless a Mortar holder attracts it (99,
            // undefendable). We only know about our own Mortar.
            let danger = self.models(&seq).any(|m| m.ab == Ab::Danger);
            let mortar = p.cards.iter().any(|c| self.cat.get(c.model).ab == Ab::AttractDanger);
            for &e in &self.enemies[..targets] {
                let mut score = self.turn_score(&seq, &self.g.players[e]);
                if danger {
                    let n = self.g.living().count().max(2) as f64;
                    score = if mortar {
                        // Our own Mortar attracts it: a certain 99 to ourselves.
                        health(p.hp, -99)
                    } else {
                        score * (n - 1.0) / n + health(p.hp, -self.declared(&seq).power) / n
                    };
                }
                let target = first.targeted().then_some(self.g.players[e].id);
                out.push(Scored { target, ..Scored::new(score, seq.clone(), kind_of(first)) });
            }
            if first.ab == Ab::AbsorbHP && first.targeted() && first.hit == 0 && !self.models(&seq).any(|m| m.ab == Ab::AttackEveryEnemy) {
                let power = self.declared(&seq).power;
                let after = ((p.hp - power).max(0) + power).min(99);
                if after > p.hp {
                    let score = health(p.hp, after - p.hp) - self.expense(&seq);
                    out.push(Scored { target: Some(p.id), ..Scored::new(score, seq.clone(), "self_absorb") });
                }
            }
        }
        let owned = self.items.iter().filter(|i| i.slot != VIRTUAL);
        if !owned.clone().any(|i| self.cat.get(i.model).cat == Cat::Weapon) {
            let score = if owned.count() < CAPACITY { self.w.pray } else { -10.0 };
            out.push(Scored::new(score, vec![], "pray"));
        }
        if self.apocalypse {
            for o in &mut out {
                let draws = if o.kind == "pray" { 1 } else { self.draws(&o.seq) };
                o.score -= self.devil_cost(draws, p.hp);
            }
        }
        if out.is_empty() {
            out.push(Scored::new(-1e9, vec![], "stuck"));
        }
        out
    }

    /// Cards replenished after playing `seq` (Discard draws none, Sell one).
    fn draws(&self, seq: &[usize]) -> usize {
        match seq.first().map(|&i| self.m(i).ab) {
            None | Some(Ab::Discard) => 0,
            Some(Ab::Sell) => 1,
            _ => seq.iter().filter(|&&i| self.items[i].slot != VIRTUAL).count(),
        }
    }

    /// Expected value lost to Apocalypse devils when `draws` cards are
    /// replenished at `hp`: each draw attempt is a devil with probability
    /// `DEVIL_CHANCE`, repeating until a gift. Zero outside Apocalypse.
    fn devil_cost(&self, draws: usize, hp: i32) -> f64 {
        if !self.apocalypse || draws == 0 || self.w.devil == 0.0 {
            return 0.0;
        }
        let per_devil: f64 = self
            .g
            .pool
            .devils()
            .map(|(d, prob)| {
                let m = self.cat.get(d);
                prob * match m.ab {
                    Ab::DealDamage => -health(hp, -m.value),
                    Ab::RemoveSomething => 2.0 * 3.0,
                    _ => 0.0,
                }
            })
            .sum();
        self.w.devil * draws as f64 * per_devil * DEVIL_CHANCE / (1.0 - DEVIL_CHANCE)
    }
}

fn kind_of(m: &Card) -> &'static str {
    match m.ab {
        Ab::None => match m.cat {
            Cat::Weapon => "weapon",
            Cat::Miracle => "miracle",
            Cat::Sundry => "sundry",
            _ => "other",
        },
        a => a.name(),
    }
}

/// Up to `k` best options for the awaiting player `me`, best first (stable).
pub fn ranked(g: &Game, me: usize, k: usize) -> Vec<(f64, Cmd, &'static str)> {
    ranked_with(g, me, k, default_params())
}
pub fn ranked_with(g: &Game, me: usize, k: usize, w: &Params) -> Vec<(f64, Cmd, &'static str)> {
    let ctx = Ctx::new(g, me, w);
    let mut opts = ctx.options();
    opts.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut out: Vec<(f64, Cmd, &'static str)> = Vec::with_capacity(k);
    for o in &opts {
        if out.len() >= k {
            break;
        }
        let cmd = ctx.cmd(o);
        if !out.iter().any(|(_, c, _)| *c == cmd) {
            out.push((o.score, cmd, o.kind));
        }
    }
    out
}

/// Highest-scoring option; the first maximum wins ties.
pub fn decide(g: &Game, me: usize) -> Cmd {
    decide_with(g, me, default_params())
}
pub fn decide_with(g: &Game, me: usize, w: &Params) -> Cmd {
    let ctx = Ctx::new(g, me, w);
    let opts = ctx.options();
    let mut best = 0;
    for (i, o) in opts.iter().enumerate() {
        if o.score > opts[best].score {
            best = i;
        }
    }
    opts.get(best).map_or_else(Cmd::pass, |o| ctx.cmd(o))
}
