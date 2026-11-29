//! Ordered card-selection legality (client `jM.ev`), MP cost, and the bounded
//! candidate enumerator shared by the engine's validation and the policies.
use crate::cards::{Ab, Cat, Catalog, Effect, Elem};

/// A selectable card. `slot` is its hand index, or `VIRTUAL` for the
/// always-available Discard/Sacrifice action (wire id 0).
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub slot: u8,
    pub id: i32,
    pub model: u16,
    pub used: bool,
}
pub const VIRTUAL: u8 = u8::MAX;

/// Public view of a pending attack, folded from its ordered model list.
#[derive(Clone, Debug)]
pub struct AtkInfo {
    pub source: usize,
    pub power: i32,
    pub damaging: bool,
    pub cat: Cat,
    pub elem: Elem,
    pub cp: i32,
    pub models: Vec<u16>,
}

impl AtkInfo {
    /// `wire_atk` overrides the first card's base power when positive.
    pub fn fold(cat: &Catalog, source: usize, models: &[u16], wire_atk: i32, cp: i32) -> Self {
        let mut ids = models.to_vec();
        if ids.len() >= 2 && cat.get(ids[0]).ab == Ab::CallPhenomenon {
            ids.remove(0);
        }
        let first = ids.first().map(|&i| cat.get(i));
        let mut power = wire_atk;
        let damaging = power != 0 || first.is_some_and(|m| m.atk > 0 || m.cat == Cat::Weapon);
        if power <= 0 {
            power = first.map_or(power, |m| m.atk);
        }
        let mut elem = first.map_or(Elem::None, |m| m.elem);
        for &i in ids.iter().skip(1) {
            let m = cat.get(i);
            match m.ab {
                Ab::DoubleAtk => power *= 2,
                Ab::CutCost => {}
                _ => power += m.atk,
            }
            elem = match m.ab {
                Ab::FilterAtkElement => Elem::None,
                Ab::SetElement => m.elem,
                Ab::CutCost => elem,
                _ => elem.combine(m.elem),
            };
        }
        let cat_ = first.map_or(Cat::None, |m| if m.ab == Ab::CategoryWeapons { Cat::Weapon } else { m.cat });
        AtkInfo { source, power, damaging, cat: cat_, elem, cp, models: ids }
    }
}

pub fn mana(seq: &[usize], items: &[Item], cat: &Catalog) -> i32 {
    if seq.first().is_some_and(|&i| cat.get(items[i].model).ab.free_action()) {
        return 0;
    }
    let mut total = 0;
    for (n, &i) in seq.iter().enumerate() {
        let m = cat.get(items[i].model);
        if m.cat == Cat::Miracle && !seq.get(n + 1).is_some_and(|&j| cat.get(items[j].model).ab == Ab::CutCost) {
            total += m.cost;
        }
    }
    total
}

/// May `items[i]` be appended to the ordered selection `seq`?
pub fn append(seq: &[usize], i: usize, items: &[Item], cat: &Catalog, attack: Option<&AtkInfo>, dazzled: bool) -> bool {
    let m = cat.get(items[i].model);
    if !m.valid || seq.iter().any(|&j| items[j].id == items[i].id) {
        return false;
    }
    let model = |j: usize| cat.get(items[j].model);
    let Some(a) = attack else {
        let Some(&first) = seq.first() else { return m.starts() };
        let first = model(first);
        let last = model(*seq.last().unwrap());
        if matches!(first.ab, Ab::Discard | Ab::Sacrifice) {
            return m.cat != Cat::Weapon && !matches!(m.ab, Ab::Revive | Ab::AttractDanger);
        }
        if first.ab == Ab::Sell {
            return seq.len() == 1 && !items[i].used && !matches!(m.ab, Ab::Discard | Ab::Sacrifice);
        }
        if last.cat == Cat::Miracle && m.ab == Ab::CutCost {
            return true;
        }
        return m.plus && first.cat == Cat::Weapon && first.hit == 0;
    };
    if dazzled && !seq.is_empty() {
        return false;
    }
    if seq.last().is_some_and(|&j| model(j).cat == Cat::Miracle) && m.ab == Ab::CutCost {
        return true;
    }
    let after_filter = seq.is_empty() || seq.last().is_some_and(|&j| model(j).ab == Ab::FilterAtkElement);
    let elem = if seq.first().is_some_and(|&j| model(j).ab == Ab::FilterAtkElement) { Elem::None } else { a.elem };
    if m.effect(a.cat, elem) != Effect::None {
        return after_filter;
    }
    if seq.iter().any(|&j| model(j).effect(a.cat, elem) != Effect::None) {
        return false;
    }
    if !a.damaging || !(m.def > 0 || m.cat == Cat::Armor) {
        return false;
    }
    if m.ab == Ab::FilterAtkElement {
        return after_filter;
    }
    let opposite = elem.opposite();
    elem != Elem::Light && (opposite == Elem::None || m.elem == opposite || m.elem == Elem::Light)
}

/// Ordered legal selections up to `depth` cards, beam-limited to `width`
/// prefixes per depth (ranked by summed ATK+DEF, Aura bonus, minus cost).
/// Excludes the empty selection. Turn selections exclude bare trades.
pub fn enumerate(
    items: &[Item],
    cat: &Catalog,
    mp: i32,
    dazzled: bool,
    attack: Option<&AtkInfo>,
    depth: usize,
    width: usize,
) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut frontier: Vec<Vec<usize>> = vec![Vec::new()];
    for _ in 0..depth {
        let mut expanded: Vec<(i32, Vec<usize>)> = Vec::new();
        for prefix in &frontier {
            for i in 0..items.len() {
                let m = cat.get(items[i].model);
                // Discard never wins with more than one payload card; skip the
                // combinatorial tail (Sacrifice, which refills, stays open).
                if prefix.len() >= 2 && cat.get(items[prefix[0]].model).ab == Ab::Discard {
                    continue;
                }
                if let Some(&j) = prefix.last() {
                    let p = cat.get(items[j].model);
                    if attack.is_some() {
                        // Plain armor commutes: keep one canonical (descending id) order.
                        if m.cat == Cat::Armor && p.cat == Cat::Armor && m.ab == Ab::None && p.ab == Ab::None && items[j].id > items[i].id {
                            continue;
                        }
                    } else if j > i && prefix.len() >= 2 {
                        // Discard/Sacrifice payloads and plain plus-ATK add-ons commute
                        // (element folding is associative and commutative): ascending order.
                        let lead = cat.get(items[prefix[0]].model).ab;
                        let plain = |c: &crate::cards::Card| c.plus && c.ab == Ab::None;
                        if matches!(lead, Ab::Discard | Ab::Sacrifice) || (plain(m) && plain(p)) {
                            continue;
                        }
                    }
                }
                if !append(prefix, i, items, cat, attack, dazzled) {
                    continue;
                }
                let mut seq = prefix.clone();
                seq.push(i);
                let cost = mana(&seq, items, cat);
                if cost <= mp && !(attack.is_none() && seq.len() == 1 && matches!(m.ab, Ab::Discard | Ab::Sacrifice | Ab::Sell)) {
                    out.push(seq.clone());
                }
                let mut key = -cost;
                for &k in &seq {
                    let c = cat.get(items[k].model);
                    key += c.atk + c.def + if c.ab == Ab::DoubleAtk { 12 } else { 0 };
                }
                expanded.push((key, seq));
            }
        }
        expanded.sort_by_key(|e| std::cmp::Reverse(e.0)); // stable: first ties win
        expanded.truncate(width);
        frontier = expanded.into_iter().map(|(_, s)| s).collect();
        if frontier.is_empty() {
            break;
        }
    }
    out
}
