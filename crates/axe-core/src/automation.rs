//! Things AxeMobile does on its own, once a minute:
//!
//! * auto-recovery: restart a miner stuck at (near) zero hashrate or without
//!   a pool, and move it to a backup pool when a restart didn't help;
//! * health alerts: an event when a miner's health turns bad;
//! * power schedules: eco or low clocks at set hours or when electricity is
//!   expensive, and the miner's own settings back afterwards;
//! * a daily config backup of every miner.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::{self, MinerRow};
use crate::health::Level;
use crate::miner::{PoolConfig, Tuning};
use crate::{prices, Engine};

/// What AxeMobile remembers about each miner between rounds.
#[derive(Debug, Clone, Default)]
pub struct MinerAuto {
    /// since when the hashrate has been too low
    low_since: Option<i64>,
    /// since when it has had no pool
    nopool_since: Option<i64>,
    /// restarts AxeMobile sent for recovery (timestamps)
    restarts: Vec<i64>,
    /// a restart for no pool already happened in this outage
    nopool_restarted: bool,
    last_level: Option<Level>,
    /// the power mode currently applied; None until the first round
    pub mode: Option<Mode>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Full,
    Eco,
    Low,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Full => "full power",
            Mode::Eco => "eco",
            Mode::Low => "low power",
        }
    }
}

/// One time window, e.g. weekdays 22:00 to 07:00 in eco.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Window {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub name: String,
    /// 0 = Monday … 6 = Sunday; empty means every day
    #[serde(default)]
    pub days: Vec<u8>,
    /// "HH:MM"
    pub from: String,
    pub to: String,
    pub mode: Mode,
    /// only miners in this group; empty for all
    #[serde(default)]
    pub group: String,
}

fn yes() -> bool {
    true
}

fn hm(s: &str) -> Option<i64> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

impl Window {
    /// Is this window on at `minute` of the day on `weekday` (0 = Monday)?
    pub fn active(&self, weekday: u8, minute: i64) -> bool {
        if !self.enabled {
            return false;
        }
        let (Some(a), Some(b)) = (hm(&self.from), hm(&self.to)) else { return false };
        let day_ok = |d: u8| self.days.is_empty() || self.days.contains(&d);
        if a <= b {
            day_ok(weekday) && minute >= a && minute < b
        } else {
            // crosses midnight: the evening belongs to today, the morning to yesterday's window
            (day_ok(weekday) && minute >= a) || (day_ok((weekday + 6) % 7) && minute < b)
        }
    }
}

pub fn windows(e: &Engine) -> Vec<Window> {
    serde_json::from_str(&e.setting("schedules")).unwrap_or_default()
}

/// Local (weekday, minute of day) from the `tz_offset` setting.
pub fn local_now(e: &Engine) -> (u8, i64) {
    let off: i64 = e.setting("tz_offset").parse().unwrap_or(0);
    let t = db::now() + off * 60;
    let days = t.div_euclid(86_400);
    // 1970-01-01 was a Thursday (3 with Monday = 0)
    (((days + 3).rem_euclid(7)) as u8, t.rem_euclid(86_400) / 60)
}

/// The mode a miner should be in right now, and why.
pub fn wanted(e: &Engine, m: &MinerRow) -> (Mode, String) {
    // a mode set by hand (or by Home Assistant) wins over everything
    match e.setting(&format!("mode_override_{}", m.id)).as_str() {
        "full" => return (Mode::Full, "set by hand".into()),
        "eco" => return (Mode::Eco, "set by hand".into()),
        "low" => return (Mode::Low, "set by hand".into()),
        _ => {}
    }
    let (wd, min) = local_now(e);
    let mut best = (Mode::Full, String::new());
    for w in windows(e) {
        if (w.group.is_empty() || w.group == m.grp) && w.active(wd, min) && w.mode > best.0 {
            best = (w.mode, if w.name.is_empty() { format!("schedule {}-{}", w.from, w.to) } else { w.name.clone() });
        }
    }
    if e.setting("price_source") != "off" {
        let group = e.setting("price_group");
        if group.is_empty() || group == m.grp {
            let max: f64 = e.setting("price_max").parse().unwrap_or(0.0);
            if let Some(p) = e.price.read().unwrap().clone() {
                if max > 0.0 && p.value > max && db::now() < p.until + 300 {
                    let mode = if e.setting("price_mode") == "low" { Mode::Low } else { Mode::Eco };
                    if mode > best.0 {
                        best = (mode, format!("electricity at {}{:.3}/kWh", p.currency, p.value));
                    }
                }
            }
        }
    }
    best
}

fn pct(e: &Engine, mode: Mode) -> f64 {
    match mode {
        Mode::Full => 1.0,
        Mode::Eco => e.setting("eco_pct").parse::<f64>().unwrap_or(75.0).clamp(30.0, 100.0) / 100.0,
        Mode::Low => e.setting("low_pct").parse::<f64>().unwrap_or(40.0).clamp(10.0, 100.0) / 100.0,
    }
}

/// Puts a miner into `mode`. The miner's own tuning is saved the first time
/// it leaves full power and written back when it returns.
async fn apply_mode(e: &Engine, m: &MinerRow, mode: Mode) -> anyhow::Result<()> {
    let key = format!("sched_base_{}", m.id);
    let saved: Option<Tuning> = serde_json::from_str(&e.setting(&key)).ok();
    if mode == Mode::Full {
        let Some(base) = saved else { return Ok(()) };
        e.client.set_tuning(&m.ip, &m.kind, &m.session, &base).await?;
        let _ = e.db.set_setting(&key, "");
    } else {
        let base = match saved {
            Some(b) => b,
            None => {
                let t = e.client.tuning(&m.ip, &m.kind, &m.session).await?;
                let _ = e.db.set_setting(&key, &serde_json::to_string(&t)?);
                t
            }
        };
        let freq = base.freq.ok_or_else(|| anyhow::anyhow!("the miner didn't report its clock"))?;
        let t = Tuning {
            // AxeForge's auto-tune would undo the lower clock
            auto_tune: base.auto_tune.map(|_| false),
            freq: Some((freq * pct(e, mode)).round().max(50.0)),
            ..Default::default()
        };
        e.client.set_tuning(&m.ip, &m.kind, &m.session, &t).await?;
    }
    if m.kind == crate::miner::AXEOS {
        // AxeOS only takes a new clock after a restart
        e.restart(m).await?;
    }
    Ok(())
}

fn name(m: &MinerRow) -> String {
    if m.name.is_empty() { m.ip.clone() } else { m.name.clone() }
}

/// Swaps the first pool for the backup pool, keeping the miner's username.
async fn to_backup_pool(e: &Engine, m: &MinerRow, backup: &str) -> anyhow::Result<()> {
    let (host, port) = backup.rsplit_once(':').ok_or_else(|| anyhow::anyhow!("backup pool should be host:port"))?;
    let port: u32 = port.trim().parse()?;
    let cur = e.client.pools(&m.ip, &m.kind, &m.session).await?;
    let user = cur.pools.first().map(|p| p.user.clone()).unwrap_or_default();
    let cfg = PoolConfig {
        pools: vec![crate::miner::PoolEntry { enabled: true, url: host.trim().to_string(), port, user, pass: String::new(), weight: None, connected: None }],
        mode: String::new(),
        needs_restart: false,
    };
    e.client.set_pools(&m.ip, &m.kind, &m.session, &cfg).await?;
    if m.kind == crate::miner::AXEOS {
        e.restart(m).await?;
    }
    Ok(())
}

/// One round over every miner.
pub async fn tick(e: &Arc<Engine>) {
    let miners = e.db.miners().unwrap_or_default();
    let now = db::now();
    let on = e.setting("ar_enabled") == "1";
    let low_min: i64 = e.setting("ar_low_min").parse().unwrap_or(10).max(2);
    let nopool_min: i64 = e.setting("ar_nopool_min").parse().unwrap_or(10).max(2);
    let max_day: usize = e.setting("ar_max_day").parse().unwrap_or(3);
    let backup = e.setting("ar_backup_pool");

    for m in &miners {
        // leave a miner alone while its firmware updates or the tuner runs on it
        let busy = e.ota.read().unwrap().get(&m.id).is_some_and(|p| p.running)
            || e.tuner.read().unwrap().as_ref().is_some_and(|r| r.running && r.miner_id == m.id);
        if busy {
            continue;
        }
        let live = e.live_of(m.id);
        let mut st = e.auto.read().unwrap().get(&m.id).cloned().unwrap_or_default();
        st.restarts.retain(|t| now - t < 86_400);
        let grace = now - live.restart_sent < 300;

        // ---- health turning bad
        if live.online || live.fails > 0 {
            let h = e.health_of(m);
            let lvl = h.report.level;
            if lvl == Level::Bad && st.last_level.is_some_and(|l| l != Level::Bad) {
                if let Some(i) = h.report.issues.iter().find(|i| i.level == Level::Bad && i.code != "offline") {
                    let _ = e.db.add_event(Some(m.id), "health", &format!("{}: {}", name(m), i.title));
                }
            }
            st.last_level = Some(lvl);
        }

        // ---- auto-recovery
        if let (true, Some(s)) = (live.online, live.snap.as_ref()) {
            let low = match (s.hashrate, s.expected) {
                (Some(h), Some(x)) if x > 0.0 => h < x * 0.25,
                (Some(h), _) => h <= 0.0,
                _ => false,
            };
            st.low_since = if low { st.low_since.or(Some(now)) } else { None };
            let nopool = s.pool_connected == Some(false);
            if !nopool {
                st.nopool_since = None;
                st.nopool_restarted = false;
            } else if st.nopool_since.is_none() {
                st.nopool_since = Some(now);
            }

            if on && !grace && st.restarts.len() < max_day {
                let n = name(m);
                if st.low_since.is_some_and(|t| now - t >= low_min * 60) {
                    match e.restart(m).await {
                        Ok(_) => {
                            st.restarts.push(now);
                            st.low_since = None;
                            let _ = e.db.add_event(Some(m.id), "recovery", &format!("{n} was hashing under 25% of expected for {low_min} min, restarted it"));
                        }
                        Err(x) => tracing::warn!("recovery restart {n}: {x}"),
                    }
                } else if st.nopool_since.is_some_and(|t| now - t >= nopool_min * 60) {
                    if !st.nopool_restarted {
                        if e.restart(m).await.is_ok() {
                            st.restarts.push(now);
                            st.nopool_restarted = true;
                            st.nopool_since = Some(now);
                            let _ = e.db.add_event(Some(m.id), "recovery", &format!("{n} had no pool for {nopool_min} min, restarted it"));
                        }
                    } else if !backup.trim().is_empty() {
                        match to_backup_pool(e, m, &backup).await {
                            Ok(()) => {
                                st.restarts.push(now);
                                st.nopool_since = None;
                                let _ = e.db.add_event(Some(m.id), "recovery", &format!("{n} still had no pool after a restart, switched it to {}", backup.trim()));
                            }
                            Err(x) => tracing::warn!("backup pool {n}: {x}"),
                        }
                    }
                }
            }
        } else {
            st.low_since = None;
        }

        // ---- power schedule
        if live.online {
            let (mode, why) = wanted(e, m);
            if Some(mode) != st.mode {
                match apply_mode(e, m, mode).await {
                    Ok(()) => {
                        // the first round after start only reports a change away from full
                        if st.mode.is_some() || mode != Mode::Full {
                            let msg = if mode == Mode::Full {
                                format!("{} back to full power", name(m))
                            } else {
                                format!("{} switched to {} ({why})", name(m), mode.name())
                            };
                            let _ = e.db.add_event(Some(m.id), "schedule", &msg);
                        }
                        st.mode = Some(mode);
                    }
                    Err(x) => tracing::warn!("schedule {}: {x}", name(m)),
                }
            }
        }

        // ---- daily config backup
        if live.online && now - e.db.last_backup(m.id).unwrap_or(0) > 86_400 {
            let _ = crate::backup::take(e, m, "automatic").await;
        }

        e.auto.write().unwrap().insert(m.id, st);
    }
}

pub async fn run(e: Arc<Engine>) {
    let mut price_at = 0i64;
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let src = e.setting("price_source");
        if src != "off" && db::now() - price_at > 15 * 60 {
            price_at = db::now();
            match prices::fetch(&e.client, &src, &e.setting("price_area"), &e.setting("price_token")).await {
                Ok(p) => *e.price.write().unwrap() = Some(p),
                Err(x) => tracing::debug!("price: {x}"),
            }
        } else if src == "off" {
            *e.price.write().unwrap() = None;
        }
        tick(&e).await;
    }
}

/// Status for the Automation page.
pub fn status(e: &Engine) -> Value {
    let auto = e.auto.read().unwrap();
    let miners: Vec<Value> = e
        .db
        .miners()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let st = auto.get(&m.id).cloned().unwrap_or_default();
            let (want, why) = wanted(e, m);
            json!({
                "id": m.id,
                "name": name(m),
                "group": m.grp,
                "mode": st.mode.unwrap_or_default(),
                "wanted": want,
                "why": why,
                "recovery_restarts_24h": st.restarts.len(),
            })
        })
        .collect();
    json!({
        "price": *e.price.read().unwrap(),
        "miners": miners,
        "local": local_now(e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(from: &str, to: &str, days: Vec<u8>) -> Window {
        Window { enabled: true, name: String::new(), days, from: from.into(), to: to.into(), mode: Mode::Eco, group: String::new() }
    }

    #[test]
    fn windows() {
        let night = w("22:00", "07:00", vec![]);
        assert!(night.active(0, 23 * 60));
        assert!(night.active(1, 6 * 60 + 59));
        assert!(!night.active(1, 7 * 60));
        assert!(!night.active(1, 12 * 60));
        // weekdays only: Friday night counts, Saturday night doesn't,
        // and Saturday morning still belongs to Friday's window
        let wk = w("22:00", "07:00", vec![0, 1, 2, 3, 4]);
        assert!(wk.active(4, 23 * 60));
        assert!(!wk.active(5, 23 * 60));
        assert!(wk.active(5, 3 * 60));
        assert!(!wk.active(6, 3 * 60));
        let day = w("09:00", "17:00", vec![]);
        assert!(day.active(3, 9 * 60));
        assert!(!day.active(3, 17 * 60));
        assert!(!w("bad", "17:00", vec![]).active(0, 600));
    }
}
