//! Typed card catalog, decoded once from the game's `i18n/{lang}.json`.
//! Model IDs are catalog index + 1; model 0 is an invalid placeholder.
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Cat {
    #[default]
    None,
    Trade,
    Weapon,
    Armor,
    Sundry,
    Miracle,
    Devil,
    Guardian,
    Phenomenon,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Elem {
    #[default]
    None,
    Fire,
    Water,
    Wood,
    Stone,
    Light,
    Dark,
}

impl Elem {
    fn parse(s: &str) -> Self {
        match s {
            "fire" => Self::Fire,
            "water" => Self::Water,
            "wood" => Self::Wood,
            "stone" => Self::Stone,
            "light" => Self::Light,
            "darkness" => Self::Dark,
            _ => Self::None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Fire => "fire",
            Self::Water => "water",
            Self::Wood => "wood",
            Self::Stone => "stone",
            Self::Light => "light",
            Self::Dark => "darkness",
        }
    }
    /// Element folding for combined attacks (client `pq`/`l9`).
    pub fn combine(self, other: Self) -> Self {
        use Elem::*;
        if self == other {
            self
        } else if self == None || other == None || self == Dark || other == Dark {
            None
        } else if self == Light {
            other
        } else if other == Light {
            self
        } else {
            None
        }
    }
    /// The basic element that defends against this one (light always works too).
    pub fn opposite(self) -> Self {
        match self {
            Self::Fire => Self::Water,
            Self::Water => Self::Fire,
            Self::Wood => Self::Stone,
            Self::Stone => Self::Wood,
            _ => Self::None,
        }
    }
}

/// Curse bit flags. Diseases (cold→fever→hell→heaven) are exclusive stages.
pub type Curses = u16;
pub mod curse {
    use super::Curses;
    pub const COLD: Curses = 1;
    pub const FEVER: Curses = 2;
    pub const HELL: Curses = 4;
    pub const HEAVEN: Curses = 8;
    pub const FOG: Curses = 16;
    pub const DREAM: Curses = 32;
    pub const FLASH: Curses = 64;
    pub const DARKCLOUD: Curses = 128;
    pub const DISEASES: Curses = COLD | FEVER | HELL | HEAVEN;
    pub const MILD: Curses = COLD | FEVER | FOG | FLASH;
    pub const ALL: [(Curses, &str); 8] = [
        (COLD, "cold"),
        (FEVER, "fever"),
        (HELL, "hell"),
        (HEAVEN, "heaven"),
        (FOG, "fog"),
        (DREAM, "dream"),
        (FLASH, "flash"),
        (DARKCLOUD, "darkcloud"),
    ];
    pub fn parse(s: &str) -> Curses {
        ALL.iter().find(|(_, n)| *n == s).map_or(0, |(c, _)| *c)
    }
    pub fn names(c: Curses) -> Vec<&'static str> {
        ALL.iter().filter(|(b, _)| c & b != 0).map(|(_, n)| *n).collect()
    }
}

macro_rules! abilities {
    ($($v:ident = $s:literal),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
        pub enum Ab { #[default] None, $($v,)* Other }
        impl Ab {
            fn parse(s: &str) -> Self { match s { "" => Self::None, $($s => Self::$v,)* _ => Self::Other } }
            pub fn name(self) -> &'static str { match self { Self::None => "", $(Self::$v => $s,)* Self::Other => "other" } }
        }
    };
}
abilities! {
    Discard = "discard", Sacrifice = "sacrifice", Exchange = "exchange", Sell = "sell", Buy = "buy",
    AttackTwice = "attackTwice", AbsorbHP = "absorbHP", AddCurseOnDamage = "addCurseOnDamage",
    CutCost = "cutCost", DealSameDamage = "dealSameDamage", AtkBy2xMP = "atkBy2xMP",
    SetElement = "setElement", Danger = "danger", AttackDyingly = "attackDyingly",
    BounceWeapon = "bounceWeapon", ReflectWeapon = "reflectWeapon", BlockWeapon = "blockWeapon",
    BounceMiracle = "bounceMiracle", ReflectMiracle = "reflectMiracle", BlockMiracle = "blockMiracle",
    ReflectAnything = "reflectAnything", FilterAtkElement = "filterAtkElement",
    SelfCurse = "selfCurse", SelfCurseAndRedraw = "selfCurseAndRedraw",
    CounterAtk = "counterAtk", Counter2xAtk = "counter2xAtk", CounterCurse = "counterCurse",
    CounterBoost2xMP = "counterBoost2xMP", CounterTakeCP = "counterTakeCP",
    BoostHP = "boostHP", BoostMP = "boostMP", BoostCP = "boostCP", BoostMPAndAddCurse = "boostMPAndAddCurse",
    BoostHPOrDealDamage = "boostHPOrDealDamage", RemoveMildCurses = "removeMildCurses",
    RemoveAllCurses = "removeAllCurses", SetGuardian = "setGuardian", RemoveItems = "removeItems",
    RemoveUsedMiracles = "removeUsedMiracles", CallPhenomenon = "callPhenomenon", Revive = "revive",
    AttractDanger = "attractDanger", DoubleAtk = "doubleAtk", AttackEveryEnemy = "attackEveryEnemy",
    AddCurse = "addCurse", DealDamage = "dealDamage", RemoveSomething = "removeSomething",
    BoostSomething = "boostSomething", CategoryWeapons = "categoryWeapons", AddItem = "addItem",
    BoostCPOfEverybody = "boostCPOfEverybody", BoostCPToEnemy = "boostCPToEnemy", TakeCP = "takeCP",
    SetCurseOfEverybody = "setCurseOfEverybody", SetHPOfEverybody = "setHPOfEverybody",
    CollectCPOfEverybody = "collectCPOfEverybody", SetGuardianOfEverybody = "setGuardianOfEverybody",
    AttackSomebody = "attackSomebody", ConfuseEverybody = "confuseEverybody",
    ShuffleItemsOfEverybody = "shuffleItemsOfEverybody",
}

impl Ab {
    pub fn is_counter(self) -> bool {
        matches!(
            self,
            Ab::CounterAtk | Ab::Counter2xAtk | Ab::CounterCurse | Ab::CounterBoost2xMP | Ab::CounterTakeCP
        )
    }
    /// Payload/trade actions whose whole selection costs no MP.
    pub fn free_action(self) -> bool {
        matches!(self, Ab::Discard | Ab::Sacrifice | Ab::Sell | Ab::AddItem)
    }
}

/// Defensive effect of a card against an attack of a given category/element.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    None,
    Bounce,
    Reflect,
    Block,
}

#[derive(Clone, Debug, Default)]
pub struct Card {
    pub valid: bool,
    pub name: String,
    pub cat: Cat,
    pub elem: Elem,
    pub ab: Ab,
    pub curse: Curses,
    pub atk: i32,
    pub def: i32,
    pub cost: i32,
    pub price: i32,
    pub value: i32,
    pub hit: i32,
    pub plus: bool,
    pub gift_rate: f64,
    pub appearance: f64,
    /// Guardian cards: their guardian (planet) and attack weight.
    pub guardian: String,
    pub guardian_rate: f64,
}

impl Card {
    fn from_json(v: &Value) -> Self {
        let s = |k: &str| v[k].as_str().unwrap_or("");
        let n = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
        Self {
            valid: v.as_object().is_some_and(|m| !m.is_empty()),
            name: s("name").to_owned(),
            cat: match s("category") {
                "trade" => Cat::Trade,
                "weapons" => Cat::Weapon,
                "armor" => Cat::Armor,
                "sundries" => Cat::Sundry,
                "miracles" => Cat::Miracle,
                "devils" => Cat::Devil,
                "guardians" => Cat::Guardian,
                "phenomena" => Cat::Phenomenon,
                _ => Cat::None,
            },
            elem: Elem::parse(s("element")),
            ab: Ab::parse(s("ability")),
            curse: curse::parse(s("curse")),
            atk: n("atk"),
            def: n("def"),
            cost: n("cost"),
            price: n("price"),
            value: n("abilityValue"),
            hit: n("hitRate"),
            plus: v["isPlusAtk"].as_bool().unwrap_or(false),
            gift_rate: v["giftRate"].as_f64().unwrap_or(0.0),
            appearance: v["appearanceRate"].as_f64().unwrap_or(0.0),
            guardian: s("guardian").to_owned(),
            guardian_rate: v["guardianAttackRate"].as_f64().unwrap_or(0.0),
        }
    }

    /// May lead an attack/turn selection (client `aN.gkN`).
    pub fn starts(&self) -> bool {
        match self.cat {
            Cat::Trade | Cat::Weapon => true,
            Cat::Sundry => !self.plus && !matches!(self.ab, Ab::CutCost | Ab::Revive | Ab::AttractDanger),
            Cat::Miracle => {
                !(self.plus && self.atk == 0)
                    && !matches!(
                        self.ab,
                        Ab::BounceWeapon
                            | Ab::ReflectWeapon
                            | Ab::BlockWeapon
                            | Ab::ReflectAnything
                            | Ab::BounceMiracle
                            | Ab::ReflectMiracle
                            | Ab::BlockMiracle
                    )
            }
            _ => false,
        }
    }

    /// Requires an explicit target (percentage attacks hit every enemy instead).
    pub fn targeted(&self) -> bool {
        self.hit == 0
            && (self.atk != 0
                || self.cat == Cat::Weapon
                || matches!(
                    self.ab,
                    Ab::Sell
                        | Ab::Buy
                        | Ab::AddCurse
                        | Ab::RemoveItems
                        | Ab::RemoveUsedMiracles
                        | Ab::BoostHPOrDealDamage
                        | Ab::BoostMPAndAddCurse
                ))
    }

    pub fn effect(&self, cat: Cat, elem: Elem) -> Effect {
        if self.ab == Ab::ReflectAnything {
            return Effect::Reflect;
        }
        match (cat, self.ab) {
            (Cat::Weapon, Ab::BounceWeapon) if elem == Elem::None => Effect::Bounce,
            (Cat::Weapon, Ab::ReflectWeapon) if elem == Elem::None => Effect::Reflect,
            (Cat::Weapon, Ab::BlockWeapon) if elem == Elem::None => Effect::Block,
            (Cat::Miracle, Ab::BounceMiracle) => Effect::Bounce,
            (Cat::Miracle, Ab::ReflectMiracle) => Effect::Reflect,
            (Cat::Miracle, Ab::BlockMiracle) => Effect::Block,
            _ => Effect::None,
        }
    }

    /// Any defensive bounce/reflect/block ability, regardless of attack.
    pub fn is_shield(&self) -> bool {
        matches!(
            self.ab,
            Ab::BounceWeapon
                | Ab::ReflectWeapon
                | Ab::BlockWeapon
                | Ab::BounceMiracle
                | Ab::ReflectMiracle
                | Ab::BlockMiracle
                | Ab::ReflectAnything
        )
    }
}

pub struct Catalog {
    pub cards: Vec<Card>,
    /// Guardian kinds (planet names) in catalog order; a player's guardian is
    /// stored as 1 + index (0 = none).
    pub guardians: Vec<String>,
}

impl Catalog {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let items = v.get("items").unwrap_or(&v).as_array().ok_or("catalog needs an items array")?;
        let mut cards = vec![Card::default()];
        cards.extend(items.iter().map(Card::from_json));
        let mut guardians: Vec<String> = vec![];
        for c in &cards {
            if c.cat == Cat::Guardian && !c.guardian.is_empty() && !guardians.contains(&c.guardian) {
                guardians.push(c.guardian.clone());
            }
        }
        Ok(Self { cards, guardians })
    }
    pub fn load(path: &str) -> Result<Self, String> {
        Self::from_json(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?)
    }
    /// Default location used by the pygodfield library's catalog cache.
    pub fn default_path() -> String {
        std::env::var("GODFIELD_CATALOG").unwrap_or_else(|_| {
            format!("{}/.cache/godfield/i18n-en.json", std::env::var("HOME").unwrap_or_default())
        })
    }
    #[inline]
    pub fn get(&self, id: u16) -> &Card {
        self.cards.get(id as usize).unwrap_or(&self.cards[0])
    }
    pub fn len(&self) -> usize {
        self.cards.len()
    }
    /// Guardian kind (1-based) by planet name.
    pub fn guardian_kind(&self, name: &str) -> Option<u8> {
        self.guardians.iter().position(|g| g == name).map(|i| i as u8 + 1)
    }
    /// A guardian's attack cards with their weights.
    pub fn guardian_cards(&self, kind: u8) -> Vec<(u16, f64)> {
        let Some(name) = self.guardians.get(kind as usize - 1) else { return vec![] };
        (1..self.cards.len() as u16).filter(|&m| self.get(m).cat == Cat::Guardian && &self.get(m).guardian == name).map(|m| (m, self.get(m).guardian_rate)).collect()
    }
    pub fn is_empty(&self) -> bool {
        self.cards.len() <= 1
    }
    /// Cards whose mechanics the simulator fully supports (the evaluation pool).
    /// Gift models the simulator fully supports (cards with unverified
    /// mechanics are left out of simulated deals).
    pub fn supported_pool(&self) -> Vec<u16> {
        self.pool_without(&[Ab::RemoveUsedMiracles], 0)
    }
    /// The gift pool of the legacy engine, for exact replays of its traces.
    pub fn legacy_pool(&self) -> Vec<u16> {
        self.pool_without(
            &[
                Ab::SetGuardian,
                Ab::Danger,
                Ab::AttackDyingly,
                Ab::SelfCurseAndRedraw,
                Ab::CounterAtk,
                Ab::Counter2xAtk,
                Ab::CounterCurse,
                Ab::CounterTakeCP,
                Ab::RemoveUsedMiracles,
                Ab::CallPhenomenon,
                Ab::AttractDanger,
            ],
            curse::FOG | curse::DREAM,
        )
    }
    fn pool_without(&self, excluded: &[Ab], curses: Curses) -> Vec<u16> {
        (1..self.cards.len())
            .filter(|&i| {
                let c = &self.cards[i];
                c.gift_rate > 0.0 && !excluded.contains(&c.ab) && c.curse & curses == 0
            })
            .map(|i| i as u16)
            .collect()
    }
}
