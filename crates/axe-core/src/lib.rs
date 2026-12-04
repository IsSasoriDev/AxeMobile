//! AxeMobile engine. The desktop app and the Umbrel server both run this:
//! a poller that reads every miner on a timer and writes the history into
//! SQLite, plus the `/api` router the UI talks to.

pub mod alerts;
pub mod api;
pub mod auth;
pub mod automation;
pub mod backup;
pub mod db;
pub mod firmware;
pub mod ha;
pub mod health;
pub mod leaderboard;
pub mod market;
pub mod miner;
pub mod ota;
pub mod plugs;
pub mod pool;
pub mod prices;
pub mod report;
pub mod stats;
pub mod tuner;

use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures::stream::{self, StreamExt};
use serde::Serialize;
use tokio::sync::Notify;

pub use db::Db;
pub use miner::{Client, Found, Snapshot};

pub struct Config {
    pub db_path: PathBuf,
    /// When set, every `/api` call must carry `X-Axe-Token` with this value.
    pub token: Option<String>,
    /// Folder with the built web UI. None means API only.
    pub static_dir: Option<PathBuf>,
    /// Extra origins allowed to call the API (the desktop webview).
    pub cors_origins: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Live {
    pub online: bool,
    pub fails: u32,
    #[serde(skip)]
    pub hot: bool,
    #[serde(skip)]
    pub low: u32,
    /// when AxeMobile last sent this miner a restart, so the reboot that
    /// follows isn't counted as a crash
    #[serde(skip)]
    pub restart_sent: i64,
    pub last_seen: i64,
    pub error: String,
    pub snap: Option<Snapshot>,
    /// watts at the outlet, from a linked smart plug
    pub wall: Option<f64>,
}

impl Live {
    /// The power to count: the plug's wall reading when there is one, else
    /// what the miner says it draws.
    pub fn power(&self) -> Option<f64> {
        self.wall.or_else(|| self.snap.as_ref().and_then(|s| s.power))
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Fleet {
    pub total: usize,
    pub online: usize,
    pub hashrate: f64,
    pub expected: f64,
    pub power: f64,
    pub efficiency: Option<f64>,
    pub best_diff: f64,
    pub accepted: f64,
    pub rejected: f64,
    pub hottest: Option<f64>,
    pub cost_per_day: Option<f64>,
    pub currency: String,
}

pub struct Engine {
    pub db: Db,
    pub client: Client,
    pub live: RwLock<HashMap<i64, Live>>,
    pub wake: Notify,
    pub token: Option<String>,
    pub market: RwLock<Option<market::Market>>,
    pub pool: pool::Pool,
    pub pool_wake: Notify,
    /// settings pinned by the environment (Umbrel's node login); they win
    /// over the database and can't be changed from the UI
    pub fixed: RwLock<HashMap<String, String>>,
    /// latest firmware release per GitHub repo
    pub firmware: RwLock<HashMap<&'static str, firmware::Release>>,
    /// recovery and schedule state per miner
    pub auto: RwLock<HashMap<i64, automation::MinerAuto>>,
    /// the current electricity price, when a price source is set
    pub price: RwLock<Option<prices::Price>>,
    /// web UI login sessions (cookie values)
    pub sessions: RwLock<HashSet<String>>,
    /// Home Assistant / MQTT connection
    pub ha: RwLock<ha::Status>,
    /// firmware update progress per miner
    pub ota: RwLock<HashMap<i64, ota::Progress>>,
    /// the efficiency tuner's current or last run
    pub tuner: RwLock<Option<tuner::Run>>,
    /// last reading of every smart plug
    pub plug_live: RwLock<HashMap<i64, plugs::PlugLive>>,
    pub tapo: plugs::TapoCache,
}

/// Settings that are never sent back to the UI or put in a backup file.
pub const SECRETS: &[&str] = &["node_pass", "alert_telegram_token", "alert_discord", "alert_ntfy", "price_token", "web_pass", "mqtt_pass", "lb_token"];

/// A miner's health check plus the numbers behind it.
#[derive(Debug, Clone, Serialize)]
pub struct MinerHealth {
    pub id: i64,
    pub name: String,
    pub model: String,
    pub online: bool,
    #[serde(flatten)]
    pub report: health::Report,
    pub availability_24h: Option<f64>,
    pub availability_7d: Option<f64>,
    pub availability_30d: Option<f64>,
    pub reboots_24h: i64,
    pub reboots_7d: i64,
    pub firmware: String,
    pub update: Option<firmware::Update>,
}

pub const DEFAULTS: &[(&str, &str)] = &[
    ("poll_secs", "10"),
    ("theme", "default"),
    ("intro", "1"),
    ("energy_price", "0"),
    ("currency", "€"),
    ("scan_subnet", ""),
    ("tray_close", "1"),
    ("notify", "1"),
    ("alert_temp", "70"),
    ("alert_drop", "25"),
    ("market", "1"),
    ("autostart", "0"),
    ("fw_check", "1"),
    // minutes east of UTC, set by the UI, for schedules and the daily summary
    ("tz_offset", "0"),
    // phone alerts
    ("alert_telegram_token", ""),
    ("alert_telegram_chat", ""),
    ("alert_discord", ""),
    ("alert_ntfy", ""),
    ("alert_kinds", alerts::DEFAULT_KINDS),
    ("alert_summary", "0"),
    ("alert_summary_hour", "20"),
    // auto-recovery
    ("ar_enabled", "0"),
    ("ar_low_min", "10"),
    ("ar_nopool_min", "10"),
    ("ar_max_day", "3"),
    ("ar_backup_pool", ""),
    // power schedules (JSON list of windows) and the price rule
    ("schedules", "[]"),
    ("eco_pct", "75"),
    ("low_pct", "40"),
    ("price_source", "off"),
    ("price_area", ""),
    ("price_token", ""),
    ("price_max", "0"),
    ("price_mode", "eco"),
    ("price_group", ""),
    // web UI password (salt$hash), empty for none
    ("web_pass", ""),
    ("metrics", "1"),
    // smart plugs: where the Matter Server listens
    ("matter_url", "ws://127.0.0.1:5580/ws"),
    // Home Assistant over MQTT
    ("ha_enabled", "0"),
    ("mqtt_host", ""),
    ("mqtt_port", "1883"),
    ("mqtt_user", ""),
    ("mqtt_pass", ""),
    ("ha_prefix", "homeassistant"),
    // skip AxeForge miners that talk to Home Assistant themselves
    ("ha_skip_own", "1"),
    // the shared leaderboard (opt-in)
    ("lb_enabled", "0"),
    // earnings log: "eur" or "usd"
    ("earn_fiat", "eur"),
    ("lb_url", ""),
    ("lb_name", ""),
    ("lb_country", ""),
    ("lb_id", ""),
    ("lb_token", ""),
    ("pool_enabled", "0"),
    ("pool_port", "3334"),
    ("pool_address", ""),
    ("node_url", "http://127.0.0.1:8332"),
    ("node_user", ""),
    ("node_pass", ""),
    ("node_cookie", ""),
];

impl Engine {
    pub fn new(db: Db, token: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            db,
            client: Client::new(),
            live: RwLock::new(HashMap::new()),
            wake: Notify::new(),
            token,
            market: RwLock::new(None),
            pool: pool::Pool::default(),
            pool_wake: Notify::new(),
            fixed: RwLock::new(HashMap::new()),
            firmware: RwLock::new(HashMap::new()),
            auto: RwLock::new(HashMap::new()),
            price: RwLock::new(None),
            sessions: RwLock::new(HashSet::new()),
            ha: RwLock::new(ha::Status::default()),
            ota: RwLock::new(HashMap::new()),
            tuner: RwLock::new(None),
            plug_live: RwLock::new(HashMap::new()),
            tapo: tokio::sync::Mutex::new(HashMap::new()),
        })
    }

    /// Pins a setting (see `fixed`).
    pub fn fix(&self, key: &str, value: &str) {
        self.fixed.write().unwrap().insert(key.to_string(), value.to_string());
    }

    pub fn is_fixed(&self, key: &str) -> bool {
        self.fixed.read().unwrap().contains_key(key)
    }

    pub fn pool_config(&self) -> pool::PoolConfig {
        let all = self.settings();
        pool::config_from(|k| all.get(k).cloned().unwrap_or_default())
    }

    pub fn setting(&self, key: &str) -> String {
        if let Some(v) = self.fixed.read().unwrap().get(key) {
            return v.clone();
        }
        if let Ok(all) = self.db.settings() {
            if let Some(v) = all.get(key) {
                return v.clone();
            }
        }
        DEFAULTS.iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string()).unwrap_or_default()
    }

    pub fn settings(&self) -> HashMap<String, String> {
        let mut out: HashMap<String, String> =
            DEFAULTS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        if let Ok(all) = self.db.settings() {
            out.extend(all);
        }
        out.extend(self.fixed.read().unwrap().clone());
        out
    }

    pub fn live_of(&self, id: i64) -> Live {
        self.live.read().unwrap().get(&id).cloned().unwrap_or_default()
    }

    pub fn fleet(&self) -> Fleet {
        let miners = self.db.miners().unwrap_or_default();
        let live = self.live.read().unwrap();
        let mut f = Fleet { total: miners.len(), currency: self.setting("currency"), ..Default::default() };
        for m in &miners {
            f.best_diff = f.best_diff.max(m.best_diff);
            let Some(l) = live.get(&m.id) else { continue };
            if !l.online {
                continue;
            }
            f.online += 1;
            if let Some(s) = &l.snap {
                f.hashrate += s.hashrate.unwrap_or(0.0);
                f.expected += s.expected.unwrap_or(0.0);
                f.power += l.power().unwrap_or(0.0);
                f.accepted += s.accepted.unwrap_or(0.0);
                f.rejected += s.rejected.unwrap_or(0.0);
                f.best_diff = f.best_diff.max(s.best_diff.unwrap_or(0.0));
                if let Some(t) = s.temp {
                    f.hottest = Some(f.hottest.map_or(t, |h: f64| h.max(t)));
                }
            }
        }
        if f.hashrate > 0.0 {
            f.efficiency = Some(f.power / (f.hashrate / 1000.0));
        }
        let price: f64 = self.setting("energy_price").parse().unwrap_or(0.0);
        if price > 0.0 {
            f.cost_per_day = Some(f.power / 1000.0 * 24.0 * price);
        }
        f
    }

    /// Newer firmware for this miner, if GitHub has one.
    pub fn update_for(&self, m: &db::MinerRow, snap: Option<&Snapshot>) -> Option<firmware::Update> {
        let s = snap?;
        let fw = self.firmware.read().unwrap();
        let rel = fw.get(firmware::repo_for(&m.kind, if s.model.is_empty() { &m.model } else { &s.model }))?;
        firmware::update_for(&s.version, rel)
    }

    pub fn health_of(&self, m: &db::MinerRow) -> MinerHealth {
        let l = self.live_of(m.id);
        let now = db::now();
        let reboots_24h = self.db.reboots(m.id, now - 86_400).unwrap_or(0);
        let update = self.update_for(m, l.snap.as_ref());
        let cx = health::Context {
            online: l.online,
            needs_login: l.error == "login required",
            recent_hashrate: self.db.summary(m.id, now - 1800).ok().and_then(|s| (s.0 >= 3).then_some(s.1).flatten()),
            reboots_24h,
            alert_temp: self.setting("alert_temp").parse().unwrap_or(70.0),
            update: update.clone(),
        };
        MinerHealth {
            id: m.id,
            name: if m.name.is_empty() { m.ip.clone() } else { m.name.clone() },
            model: m.model.clone(),
            online: l.online,
            report: health::check(l.snap.as_ref(), &cx),
            availability_24h: self.db.availability(m.id, now - 86_400).ok().flatten(),
            availability_7d: self.db.availability(m.id, now - 7 * 86_400).ok().flatten(),
            availability_30d: self.db.availability(m.id, now - 30 * 86_400).ok().flatten(),
            reboots_24h,
            reboots_7d: self.db.reboots(m.id, now - 7 * 86_400).unwrap_or(0),
            firmware: l.snap.as_ref().map(|s| s.version.clone()).unwrap_or_default(),
            update,
        }
    }

    pub fn health(&self) -> Vec<MinerHealth> {
        self.db.miners().unwrap_or_default().iter().map(|m| self.health_of(m)).collect()
    }

    /// Sends a restart and remembers it, so the reboot isn't counted as a crash.
    pub async fn restart(&self, m: &db::MinerRow) -> anyhow::Result<String> {
        let msg = self.client.restart(&m.ip, &m.kind, &m.session).await?;
        if let Some(l) = self.live.write().unwrap().get_mut(&m.id) {
            l.restart_sent = db::now();
        }
        Ok(msg)
    }

    /// Reads every miner once and records what changed.
    pub async fn poll_once(&self) {
        let miners = match self.db.miners() {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("db: {e}");
                return;
            }
        };
        let results = stream::iter(miners.into_iter())
            .map(|m| async move {
                let r = self.client.snapshot(&m.ip, &m.kind, &m.session).await;
                (m, r)
            })
            .buffer_unordered(16)
            .collect::<Vec<_>>()
            .await;

        let ts = db::now();
        let walls = self.read_plugs(ts).await;
        for (m, r) in results {
            let prev = self.live_of(m.id);
            let name = if m.name.is_empty() { m.ip.clone() } else { m.name.clone() };
            let mut next = prev.clone();
            match r {
                Ok(snap) => {
                    if !prev.online && prev.snap.is_some() {
                        let _ = self.db.add_event(Some(m.id), "online", &format!("{name} is back online"));
                    }
                    if let (Some(a), Some(b)) = (prev.snap.as_ref().and_then(|s| s.uptime), snap.uptime) {
                        if b + 30.0 < a {
                            let planned = ts - prev.restart_sent < 600;
                            let _ = self.db.add_reboot(m.id, ts - b as i64, planned);
                            if planned {
                                let _ = self.db.add_event(Some(m.id), "restart", &format!("{name} restarted"));
                            } else {
                                let _ = self.db.add_event(Some(m.id), "reboot", &format!("{name} rebooted on its own"));
                            }
                        }
                    }
                    if !snap.fault.is_empty() && prev.snap.as_ref().map(|s| s.fault.as_str()) != Some(snap.fault.as_str()) {
                        let _ = self.db.add_event(Some(m.id), "fault", &format!("{name}: {}", snap.fault));
                    }
                    // a session best that went up since the last read is a share just found
                    if let (Some(now), Some(before)) = (snap.session_best, prev.snap.as_ref().filter(|_| prev.online).and_then(|s| s.session_best)) {
                        if now > before {
                            let _ = self.db.add_share_best(m.id, ts, now);
                        }
                    }
                    if let Some(d) = snap.network_diff.filter(|d| *d > 0.0) {
                        let _ = self.db.set_market_day(ts.div_euclid(86_400), None, None, Some(d));
                    }
                    let best = snap.best_diff.unwrap_or(0.0);
                    let blocks = snap.blocks.unwrap_or(0.0) as i64;
                    if best > m.best_diff || blocks > m.blocks {
                        if best > m.best_diff {
                            let _ = self.db.add_best_share(m.id, best);
                        }
                        if m.best_diff > 0.0 && best > m.best_diff {
                            let _ = self.db.add_event(
                                Some(m.id),
                                "best",
                                &format!("{name} set a new best difficulty: {}", fmt_diff(best)),
                            );
                        }
                        if blocks > m.blocks && prev.snap.is_some() {
                            let _ = self.db.add_event(Some(m.id), "block", &format!("{name} found a block!"));
                        }
                        let _ = self.db.set_records(m.id, best.max(m.best_diff), blocks.max(m.blocks));
                    }
                    if !snap.model.is_empty() && snap.model != m.model {
                        let _ = self.db.set_identity(m.id, &m.kind, &snap.model);
                    }
                    // shares since the last poll; the counters start over when
                    // the miner reboots
                    let delta = |new: Option<f64>, old: Option<f64>| match (new, old) {
                        (Some(n), Some(o)) if n >= o => n - o,
                        (Some(n), Some(_)) => n,
                        _ => 0.0,
                    };
                    let p = prev.snap.as_ref().filter(|_| prev.online);
                    let _ = self.db.add_sample(
                        m.id,
                        ts,
                        &db::Sample {
                            hashrate: snap.hashrate,
                            temp: snap.temp,
                            vr_temp: snap.vr_temp,
                            // a linked plug's wall reading is the truer number
                            power: walls.get(&m.id).copied().or(snap.power),
                            fan_rpm: snap.fan_rpm,
                            acc: delta(snap.accepted, p.and_then(|s| s.accepted)),
                            rej: delta(snap.rejected, p.and_then(|s| s.rejected)),
                        },
                    );
                    let alert_temp: f64 = self.setting("alert_temp").parse().unwrap_or(70.0);
                    if let Some(t) = snap.temp {
                        if alert_temp > 0.0 && t >= alert_temp && !prev.hot {
                            next.hot = true;
                            let _ = self.db.add_event(Some(m.id), "hot", &format!("{name} is running hot: {t:.1}°C"));
                        } else if t < alert_temp - 3.0 {
                            next.hot = false;
                        }
                    }
                    let drop_pct: f64 = self.setting("alert_drop").parse().unwrap_or(25.0);
                    if let (Some(h), Some(e)) = (snap.hashrate, snap.expected) {
                        if drop_pct > 0.0 && e > 0.0 && h < e * (1.0 - drop_pct / 100.0) {
                            next.low += 1;
                            if next.low == 3 {
                                let _ = self.db.add_event(
                                    Some(m.id),
                                    "drop",
                                    &format!("{name} hashrate dropped to {:.0}% of expected", h / e * 100.0),
                                );
                            }
                        } else {
                            next.low = 0;
                        }
                    }
                    next.online = true;
                    next.fails = 0;
                    next.last_seen = ts;
                    next.error.clear();
                    next.snap = Some(snap);
                    next.wall = walls.get(&m.id).copied();
                }
                Err(e) => {
                    let _ = self.db.add_miss(m.id, ts);
                    next.fails += 1;
                    next.error = e.to_string();
                    if next.fails >= 2 && prev.online {
                        next.online = false;
                        let _ = self.db.add_event(Some(m.id), "offline", &format!("{name} stopped answering"));
                    }
                    if next.snap.is_none() {
                        next.online = false;
                    }
                }
            }
            self.live.write().unwrap().insert(m.id, next);
        }
    }

    /// Reads every smart plug at once. Returns miner id -> wall watts for the
    /// plugs that are linked and answered.
    async fn read_plugs(&self, ts: i64) -> HashMap<i64, f64> {
        let list = self.db.plugs().unwrap_or_default();
        if list.is_empty() {
            return HashMap::new();
        }
        let results = stream::iter(list.into_iter())
            .map(|p| async move {
                let r = plugs::read(&self.tapo, &p).await;
                (p, r)
            })
            .buffer_unordered(8)
            .collect::<Vec<_>>()
            .await;
        let mut out = HashMap::new();
        let mut live = self.plug_live.write().unwrap();
        for (p, r) in results {
            let e = live.entry(p.id).or_default();
            match r {
                Ok(reading) => {
                    e.online = true;
                    e.watts = reading.watts;
                    e.energy_kwh = reading.energy_kwh;
                    e.error.clear();
                    e.last_seen = ts;
                    if let (Some(m), Some(w)) = (p.miner_id, reading.watts) {
                        out.insert(m, w);
                    }
                }
                Err(x) => {
                    e.online = false;
                    e.error = x.to_string();
                }
            }
        }
        out
    }

    /// Bitcoin price, fees and tip height from mempool.space every 5 minutes.
    pub async fn run_market(self: Arc<Self>) {
        loop {
            if self.setting("market") != "0" {
                match market::fetch(&self.client).await {
                    Ok(m) => {
                        let _ = self.db.set_market_day(db::now().div_euclid(86_400), m.usd, m.eur, None);
                        *self.market.write().unwrap() = Some(m);
                    }
                    Err(e) => tracing::debug!("market: {e}"),
                }
            }
            tokio::time::sleep(Duration::from_secs(300)).await;
        }
    }

    /// Latest firmware releases from GitHub every 6 hours, and soon after
    /// the check is switched on.
    pub async fn run_firmware(self: Arc<Self>) {
        let mut last = 0i64;
        loop {
            let on = self.setting("fw_check") != "0";
            if !on {
                self.firmware.write().unwrap().clear();
                last = 0;
            } else if db::now() - last >= 6 * 3600 {
                last = db::now();
                for repo in firmware::REPOS.into_iter().chain([firmware::APP_REPO]) {
                    match firmware::fetch(&self.client, repo).await {
                        Ok(r) => {
                            self.firmware.write().unwrap().insert(repo, r);
                        }
                        Err(e) => tracing::debug!("firmware {repo}: {e}"),
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    }

    pub async fn run_poller(self: Arc<Self>) {
        let mut last_prune = 0i64;
        loop {
            self.poll_once().await;
            let now = db::now();
            if now - last_prune > 3600 {
                let _ = self.db.prune();
                last_prune = now;
            }
            let secs: u64 = self.setting("poll_secs").parse().unwrap_or(10).clamp(3, 300);
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(secs)) => {}
                _ = self.wake.notified() => {}
            }
        }
    }

    /// Probes every host of a /24 and returns the miners that answered.
    pub async fn scan(&self, subnet: &str) -> Vec<Found> {
        let Some(base) = subnet_base(subnet) else { return vec![] };
        let hosts: Vec<String> = (1..=254).map(|i| format!("{base}.{i}")).collect();
        let mut found: Vec<Found> = stream::iter(hosts)
            .map(|ip| async move { self.client.detect(&ip).await })
            .buffer_unordered(64)
            .filter_map(|x| async move { x })
            .collect()
            .await;
        found.sort_by_key(|f| f.ip.split('.').last().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0));
        found
    }
}

/// "192.168.1", "192.168.1.0/24" or "192.168.1.77" all become "192.168.1".
pub fn subnet_base(s: &str) -> Option<String> {
    let s = s.trim().split('/').next()?;
    let parts: Vec<&str> = s.split('.').filter(|p| !p.is_empty()).collect();
    if parts.len() < 3 || parts.len() > 4 {
        return None;
    }
    for p in &parts[..3] {
        p.parse::<u8>().ok()?;
    }
    Some(parts[..3].join("."))
}

/// The /24 of the interface that routes to the internet. No packet is sent.
pub fn guess_subnet() -> String {
    let ip = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("1.1.1.1:80")?;
            s.local_addr()
        })
        .ok()
        .and_then(|a| match a.ip() {
            std::net::IpAddr::V4(v) if v != Ipv4Addr::UNSPECIFIED => Some(v),
            _ => None,
        });
    match ip {
        Some(v) => {
            let o = v.octets();
            format!("{}.{}.{}", o[0], o[1], o[2])
        }
        None => "192.168.1".into(),
    }
}

/// GH/s in, "5.70 TH/s" out.
pub fn fmt_hash(ghs: f64) -> String {
    if ghs >= 1e6 {
        format!("{:.2} PH/s", ghs / 1e6)
    } else if ghs >= 1000.0 {
        format!("{:.2} TH/s", ghs / 1000.0)
    } else {
        format!("{ghs:.0} GH/s")
    }
}

pub fn fmt_diff(d: f64) -> String {
    const U: [&str; 7] = ["", "K", "M", "G", "T", "P", "E"];
    let mut v = d;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    format!("{v:.2}{}", U[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subnets() {
        assert_eq!(subnet_base("192.168.1").as_deref(), Some("192.168.1"));
        assert_eq!(subnet_base("10.0.5.0/24").as_deref(), Some("10.0.5"));
        assert_eq!(subnet_base("10.0.5.77").as_deref(), Some("10.0.5"));
        assert_eq!(subnet_base("nope"), None);
        assert_eq!(fmt_diff(1_358_463_938.0), "1.36G");
    }
}
