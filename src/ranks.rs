use crate::PlayerProfile;

#[derive(Debug, Clone, Copy)]
pub struct RankSpec {
    pub name: &'static str,
    pub weight: i32,
    pub xp_req: u64,
    pub cost: u64,
    pub bonus: u64,
    pub multiplier: f64,
    pub max_homes: usize,
}

pub const RANKS: &[RankSpec] = &[
    RankSpec { name: "Viajante",   weight: 100, xp_req: 0,      cost: 0,      bonus: 0,     multiplier: 1.00, max_homes: 2 },
    RankSpec { name: "Iniciado",   weight: 85,  xp_req: 180,    cost: 1_200,  bonus: 250,   multiplier: 1.15, max_homes: 3 },
    RankSpec { name: "Escarlate",  weight: 70,  xp_req: 550,    cost: 3_500,  bonus: 600,   multiplier: 1.35, max_homes: 5 },
    RankSpec { name: "Arcano",     weight: 55,  xp_req: 1_300,  cost: 8_000,  bonus: 1_200, multiplier: 1.60, max_homes: 7 },
    RankSpec { name: "Soberano",   weight: 40,  xp_req: 2_800,  cost: 15_000, bonus: 2_200, multiplier: 2.00, max_homes: 10 },
    RankSpec { name: "Imortal",    weight: 25,  xp_req: 5_500,  cost: 28_000, bonus: 4_000, multiplier: 2.50, max_homes: 14 },
    RankSpec { name: "Coroa Real", weight: 10,  xp_req: 11_000, cost: 50_000, bonus: 7_500, multiplier: 3.00, max_homes: 20 },
];

pub fn spec_of(rank: &str) -> &'static RankSpec {
    RANKS
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(rank))
        .unwrap_or(&RANKS[0])
}

pub fn next_of(rank: &str) -> Option<&'static RankSpec> {
    let idx = RANKS.iter().position(|r| r.name.eq_ignore_ascii_case(rank))?;
    RANKS.get(idx + 1)
}

pub fn block_reward(block_id: &str) -> (u64, u64, &'static str) {
    let b = block_id.to_ascii_lowercase();
    if b.contains("ancient_debris") {
        (50, 28, "netherite")
    } else if b.contains("diamond_ore") {
        (28, 16, "minerio")
    } else if b.contains("emerald_ore") {
        (24, 14, "minerio")
    } else if b.contains("gold_ore") || b.contains("lapis_ore") || b.contains("redstone_ore") {
        (12, 7, "minerio")
    } else if b.contains("iron_ore") || b.contains("copper_ore") || b.contains("coal_ore") || b.contains("quartz_ore") {
        (7, 4, "minerio")
    } else if b.contains("wheat") || b.contains("carrot") || b.contains("potato") || b.contains("beetroot") || b.contains("nether_wart") {
        (6, 5, "colheita")
    } else if b.contains("_log") || b.contains("crimson_stem") || b.contains("warped_stem") {
        (3, 2, "madeira")
    } else {
        (1, 1, "bloco")
    }
}

pub fn plant_reward(block_id: &str) -> Option<(u64, u64)> {
    let b = block_id.to_ascii_lowercase();
    if b.contains("wheat")
        || b.contains("carrot")
        || b.contains("potato")
        || b.contains("beetroot")
        || b.contains("nether_wart")
        || b.contains("sapling")
        || b.contains("sugar_cane")
    {
        Some((4, 3))
    } else {
        None
    }
}

pub fn grant(
    profile: &mut PlayerProfile,
    base_coins: u64,
    base_xp: u64,
    event_mult: u64,
) -> Option<(&'static str, u64)> {
    let tier_mult = spec_of(&profile.rank).multiplier;
    let coins = ((base_coins as f64) * tier_mult * event_mult.max(1) as f64).round() as u64;
    let xp = base_xp.saturating_mul(event_mult.max(1));
    profile.balance = profile.balance.saturating_add(coins);
    profile.rank_xp = profile.rank_xp.saturating_add(xp);

    let mut promoted = None;
    let mut total_bonus = 0u64;
    while let Some(next) = next_of(&profile.rank) {
        if profile.rank_xp >= next.xp_req {
            profile.rank = next.name.to_string();
            profile.rank_weight = next.weight;
            profile.balance = profile.balance.saturating_add(next.bonus);
            total_bonus = total_bonus.saturating_add(next.bonus);
            promoted = Some((next.name, total_bonus));
        } else {
            break;
        }
    }
    promoted
}

pub fn bar_wide(xp: u64, rank: &str) -> String {
    let Some(next) = next_of(rank) else {
        return "██████████ MAX".into();
    };
    let prev = spec_of(rank).xp_req;
    let span = next.xp_req.saturating_sub(prev).max(1);
    let done = xp.saturating_sub(prev).min(span);
    let filled = ((done * 10) / span).min(10) as usize;
    format!("{}{} {}%", "█".repeat(filled), "░".repeat(10 - filled), (done * 100) / span)
}

pub fn bar_mini(xp: u64, rank: &str) -> String {
    let Some(next) = next_of(rank) else {
        return "[★★★★★]".into();
    };
    let prev = spec_of(rank).xp_req;
    let span = next.xp_req.saturating_sub(prev).max(1);
    let done = xp.saturating_sub(prev).min(span);
    let filled = ((done * 5) / span).min(5) as usize;
    format!("[{}{}]", "▪".repeat(filled), "▫".repeat(5 - filled))
}
