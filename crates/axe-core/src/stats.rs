//! Luck, share statistics and the earnings log.
//!
//! * Each share's difficulty D has P(≥ D) = 1/D per "difficulty-1 trial"
//!   (2^32 hashes). With W trials in a day, the day's best share has a median
//!   of W / ln 2. Luck is the real best over that.
//! * Earnings: what the fleet's hashrate would have earned on a pay-per-share
//!   pool each day (block subsidy only), at that day's difficulty and price,
//!   next to the power it used. Blocks found solo are listed with their value
//!   on the day, as a cost basis for taxes.

use serde::Serialize;
use serde_json::{json, Value};

use crate::db;
use crate::Engine;

const TWO32: f64 = 4_294_967_296.0;
/// Block subsidy since the April 2024 halving, in sats.
pub const SUBSIDY_SATS: f64 = 312_500_000.0;

/// Seconds until a share of difficulty `d` is expected at `ghs`.
pub fn eta_secs(d: f64, ghs: f64) -> Option<f64> {
    (ghs > 0.0).then(|| d * TWO32 / (ghs * 1e9))
}

/// Median best share over `secs` at `ghs`.
pub fn expected_best(ghs: f64, secs: f64) -> f64 {
    ghs * 1e9 * secs / TWO32 / std::f64::consts::LN_2
}

/// Sats a PPS pool would pay for `ghs` over `secs` at network difficulty `diff`.
pub fn pps_sats(ghs: f64, secs: f64, diff: f64) -> f64 {
    if diff <= 0.0 {
        return 0.0;
    }
    ghs * 1e9 * secs / (diff * TWO32) * SUBSIDY_SATS
}

#[derive(Debug, Clone, Serialize)]
pub struct LuckDay {
    pub date: String,
    pub best: Option<f64>,
    pub expected: f64,
    /// best / expected, 1.0 = exactly average
    pub luck: Option<f64>,
}

pub fn luck(e: &Engine, days: i64) -> anyhow::Result<Value> {
    let off: i64 = e.setting("tz_offset").parse::<i64>().unwrap_or(0) * 60;
    let r = crate::report::build(e, days, off, None)?;
    let first = r.days.first().map(|d| d.day).unwrap_or(0);
    let bests = e.db.day_bests(first * 86_400 - off, off)?;
    let now = db::now() + off;
    let today = now.div_euclid(86_400);
    let mut out = vec![];
    for d in &r.days {
        let secs = if d.day == today { (now.rem_euclid(86_400)) as f64 } else { 86_400.0 };
        let exp = expected_best(d.hashrate, secs);
        let best = bests.iter().filter(|(_, day, _)| *day == d.day).map(|x| x.2).fold(None, |a: Option<f64>, b| Some(a.map_or(b, |x| x.max(b))));
        out.push(LuckDay { date: d.date.clone(), best, expected: exp, luck: best.filter(|_| exp > 0.0).map(|b| b / exp) });
    }
    // per miner: best today and in the last 7 days
    let week = today - 6;
    let miners: Vec<Value> = e
        .db
        .miners()?
        .iter()
        .map(|m| {
            let mine: Vec<&(i64, i64, f64)> = bests.iter().filter(|x| x.0 == m.id).collect();
            let today_best = mine.iter().filter(|x| x.1 == today).map(|x| x.2).fold(0.0, f64::max);
            let week_best = mine.iter().filter(|x| x.1 >= week).map(|x| x.2).fold(0.0, f64::max);
            let ghs = e.live_of(m.id).snap.and_then(|s| s.hashrate).unwrap_or(0.0);
            json!({
                "id": m.id,
                "name": if m.name.is_empty() { m.ip.clone() } else { m.name.clone() },
                "today": today_best,
                "week": week_best,
                "ever": m.best_diff,
                "expected_today": expected_best(ghs, (now.rem_euclid(86_400)) as f64),
            })
        })
        .collect();
    let f = e.fleet();
    let eta: Vec<Value> = [1e8, 1e9, 1e10, 1e11, 1e12, 1e13]
        .iter()
        .map(|d| json!({"diff": d, "secs": eta_secs(*d, f.hashrate)}))
        .collect();
    let hist: Vec<Value> = e.db.pool_hist()?.into_iter().map(|(b, n)| json!({"exp": b, "n": n})).collect();
    let net = e.live.read().unwrap().values().filter_map(|l| l.snap.as_ref().and_then(|s| s.network_diff)).fold(0.0, f64::max);
    Ok(json!({
        "days": out,
        "miners": miners,
        "eta": eta,
        "block_eta_secs": eta_secs(net, f.hashrate),
        "histogram": hist,
        "hashrate": f.hashrate,
    }))
}

#[derive(Debug, Clone, Serialize)]
pub struct EarnDay {
    pub date: String,
    pub hashrate: f64,
    pub difficulty: Option<f64>,
    pub price: Option<f64>,
    pub sats: f64,
    pub value: Option<f64>,
    pub energy_kwh: f64,
    pub cost: Option<f64>,
    pub net: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlockRow {
    pub date: String,
    pub who: String,
    pub height: Option<i64>,
    pub sats: f64,
    pub value: Option<f64>,
}

/// The fiat the user picked: "usd" or "eur".
fn fiat(e: &Engine) -> (&'static str, &'static str) {
    if e.setting("earn_fiat") == "usd" { ("usd", "$") } else { ("eur", "€") }
}

pub fn earnings(e: &Engine, days: i64) -> anyhow::Result<Value> {
    let off: i64 = e.setting("tz_offset").parse::<i64>().unwrap_or(0) * 60;
    let r = crate::report::build(e, days, off, None)?;
    let (cur, sym) = fiat(e);
    let market = e.db.market_days()?;
    let now = db::now() + off;
    let today = now.div_euclid(86_400);
    // the nearest earlier day with numbers stands in for days without
    let lookup = |day: i64| -> (Option<f64>, Option<f64>) {
        let utc_day = day;
        let row = market.iter().filter(|m| m.0 <= utc_day).max_by_key(|m| m.0).or_else(|| market.iter().min_by_key(|m| m.0));
        match row {
            Some((_, usd, eur, diff)) => (if cur == "usd" { *usd } else { *eur }, *diff),
            None => (None, None),
        }
    };
    let mut out = vec![];
    for d in &r.days {
        let secs = if d.day == today { now.rem_euclid(86_400) as f64 } else { 86_400.0 };
        let (price, diff) = lookup(d.day);
        let sats = diff.map(|x| pps_sats(d.hashrate, secs, x)).unwrap_or(0.0);
        let value = price.map(|p| sats / 1e8 * p);
        // power cost is in the user's own currency setting; only net it when
        // that's the same money
        let cost = d.cost;
        let same = r.currency == sym;
        out.push(EarnDay {
            date: d.date.clone(),
            hashrate: d.hashrate,
            difficulty: diff,
            price,
            sats,
            value,
            energy_kwh: d.energy_kwh,
            cost,
            net: match (value, cost) {
                (Some(v), Some(c)) if same => Some(v - c),
                (Some(v), None) => Some(v),
                _ => None,
            },
        });
    }
    // solo blocks: from miners and from AxePool
    let mut blocks: Vec<BlockRow> = vec![];
    for ev in e.db.events_of_kind("block", 1000)? {
        let day = (ev.ts + off).div_euclid(86_400);
        let (price, _) = lookup(day);
        blocks.push(BlockRow { date: crate::report::date(day), who: ev.message.clone(), height: None, sats: SUBSIDY_SATS, value: price.map(|p| SUBSIDY_SATS / 1e8 * p) });
    }
    for b in e.db.pool_blocks(1000)?.into_iter().filter(|b| b.result == "accepted") {
        let day = (b.ts + off).div_euclid(86_400);
        let (price, _) = lookup(day);
        let sats = b.reward as f64;
        blocks.push(BlockRow { date: crate::report::date(day), who: format!("AxePool: {}", b.worker), height: Some(b.height), sats, value: price.map(|p| sats / 1e8 * p) });
    }
    let total_sats: f64 = out.iter().map(|d| d.sats).sum();
    let total_value: f64 = out.iter().filter_map(|d| d.value).sum();
    let total_cost: f64 = out.iter().filter_map(|d| d.cost).sum();
    Ok(json!({
        "days": out,
        "blocks": blocks,
        "fiat": cur,
        "symbol": sym,
        "power_currency": r.currency,
        "total": {"sats": total_sats, "value": total_value, "cost": total_cost},
    }))
}

pub fn earnings_csv(e: &Engine, days: i64) -> anyhow::Result<String> {
    let v = earnings(e, days)?;
    let f = |x: &Value| x.as_f64().map(|n| format!("{n:.2}")).unwrap_or_default();
    let mut s = format!(
        "date,avg_hashrate_ghs,network_difficulty,btc_price_{fiat},pps_sats,pps_value_{fiat},energy_kwh,power_cost,net\n",
        fiat = v["fiat"].as_str().unwrap_or("eur")
    );
    for d in v["days"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "{},{},{},{},{:.0},{},{},{},{}\n",
            d["date"].as_str().unwrap_or(""),
            f(&d["hashrate"]),
            d["difficulty"].as_f64().map(|x| format!("{x:.0}")).unwrap_or_default(),
            f(&d["price"]),
            d["sats"].as_f64().unwrap_or(0.0),
            f(&d["value"]),
            f(&d["energy_kwh"]),
            f(&d["cost"]),
            f(&d["net"])
        ));
    }
    let blocks = v["blocks"].as_array().cloned().unwrap_or_default();
    if !blocks.is_empty() {
        s.push_str("\nsolo_block_date,found_by,height,reward_sats,value_on_the_day\n");
        for b in blocks {
            s.push_str(&format!(
                "{},{},{},{:.0},{}\n",
                b["date"].as_str().unwrap_or(""),
                b["who"].as_str().unwrap_or("").replace(',', " "),
                b["height"].as_i64().map(|h| h.to_string()).unwrap_or_default(),
                b["sats"].as_f64().unwrap_or(0.0),
                f(&b["value"])
            ));
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maths() {
        // 1 TH/s finds a 1M share every ~71.6 minutes, a 1G share every ~50 days
        let s = eta_secs(1e6, 1000.0).unwrap();
        assert!((s - 4294.97).abs() < 0.1, "{s}");
        // a day at 1 TH/s: 20.1M trials, median best ≈ 29M
        let b = expected_best(1000.0, 86_400.0);
        assert!((b / 2.902e7 - 1.0).abs() < 0.01, "{b}");
        // 1 PH/s at difficulty 100T, one day: 0.00632 blocks' worth of subsidy
        let sats = pps_sats(1e6, 86_400.0, 1e14);
        assert!((sats - 62_865.0).abs() < 50.0, "{sats}");
        assert_eq!(pps_sats(1.0, 1.0, 0.0), 0.0);
    }
}
