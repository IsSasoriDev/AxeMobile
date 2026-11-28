//! Achievements, earned from what the fleet really does.

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
}

impl Rarity {
    pub fn name(self) -> &'static str {
        match self {
            Rarity::Common => "Common",
            Rarity::Uncommon => "Uncommon",
            Rarity::Rare => "Rare",
            Rarity::Epic => "Epic",
            Rarity::Legendary => "Legendary",
        }
    }
}

pub struct Ach {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub rarity: Rarity,
}

pub const ACHIEVEMENTS: &[Ach] = &[
    Ach { id: "hw-first", name: "First Miner", desc: "Add your first miner", rarity: Rarity::Common },
    Ach { id: "hw-3", name: "Small Fleet", desc: "Run 3 miners", rarity: Rarity::Uncommon },
    Ach { id: "hw-5", name: "Mining Squad", desc: "Run 5 miners", rarity: Rarity::Rare },
    Ach { id: "hw-10", name: "Hash Army", desc: "Run 10 miners", rarity: Rarity::Epic },
    Ach { id: "hr-500", name: "Half Terra", desc: "Fleet hashrate of 500 GH/s", rarity: Rarity::Uncommon },
    Ach { id: "hr-1t", name: "Terra Club", desc: "Fleet hashrate of 1 TH/s", rarity: Rarity::Rare },
    Ach { id: "hr-5t", name: "Hash Farm", desc: "Fleet hashrate of 5 TH/s", rarity: Rarity::Epic },
    Ach { id: "hr-10t", name: "Ten Tera", desc: "Fleet hashrate of 10 TH/s", rarity: Rarity::Legendary },
    Ach { id: "d-1m", name: "Millionaire", desc: "Best share above 1M", rarity: Rarity::Common },
    Ach { id: "d-100m", name: "Hundred Million", desc: "Best share above 100M", rarity: Rarity::Uncommon },
    Ach { id: "d-1g", name: "Giga Share", desc: "Best share above 1G", rarity: Rarity::Rare },
    Ach { id: "d-100g", name: "Big Fish", desc: "Best share above 100G", rarity: Rarity::Epic },
    Ach { id: "d-1t", name: "Tera Share", desc: "Best share above 1T", rarity: Rarity::Legendary },
    Ach { id: "block", name: "BLOCK FOUND!", desc: "Find a Bitcoin block", rarity: Rarity::Legendary },
    Ach { id: "up-1h", name: "First Hour", desc: "A miner up for an hour", rarity: Rarity::Common },
    Ach { id: "up-24h", name: "Day Shift", desc: "A miner up for 24 hours", rarity: Rarity::Uncommon },
    Ach { id: "up-7d", name: "Weekly Warrior", desc: "A miner up for 7 days", rarity: Rarity::Rare },
    Ach { id: "up-30d", name: "Monthly Machine", desc: "A miner up for 30 days", rarity: Rarity::Epic },
    Ach { id: "eff-20", name: "Efficient", desc: "Fleet under 20 J/TH", rarity: Rarity::Rare },
];

pub struct Facts {
    pub miners: usize,
    pub fleet_ghs: f64,
    pub best_diff: f64,
    pub blocks: i64,
    pub max_uptime: f64,
    pub efficiency: Option<f64>,
}

pub fn earned(id: &str, f: &Facts) -> bool {
    match id {
        "hw-first" => f.miners >= 1,
        "hw-3" => f.miners >= 3,
        "hw-5" => f.miners >= 5,
        "hw-10" => f.miners >= 10,
        "hr-500" => f.fleet_ghs >= 500.0,
        "hr-1t" => f.fleet_ghs >= 1000.0,
        "hr-5t" => f.fleet_ghs >= 5000.0,
        "hr-10t" => f.fleet_ghs >= 10000.0,
        "d-1m" => f.best_diff >= 1e6,
        "d-100m" => f.best_diff >= 1e8,
        "d-1g" => f.best_diff >= 1e9,
        "d-100g" => f.best_diff >= 1e11,
        "d-1t" => f.best_diff >= 1e12,
        "block" => f.blocks > 0,
        "up-1h" => f.max_uptime >= 3600.0,
        "up-24h" => f.max_uptime >= 86400.0,
        "up-7d" => f.max_uptime >= 7.0 * 86400.0,
        "up-30d" => f.max_uptime >= 30.0 * 86400.0,
        "eff-20" => f.efficiency.is_some_and(|e| e > 0.0 && e < 20.0),
        _ => false,
    }
}
