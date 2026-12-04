//! Home Assistant over MQTT. AxeMobile announces every miner (AxeOS ones
//! too) with MQTT discovery, publishes their numbers every 15 seconds and
//! takes commands back: restart, back up, power mode, firmware update,
//! AxeForge's quiet hours and heater mode, and auto-recovery for the fleet.
//!
//! Topics live under `axemobile/`; discovery under the HA prefix
//! (`homeassistant` by default). AxeForge 1.5.1+ miners that already talk to
//! Home Assistant themselves are skipped unless asked otherwise.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rumqttc::{AsyncClient, Event, LastWill, MqttOptions, Packet, QoS};
use serde_json::{json, Value};

use crate::db::{self, MinerRow};
use crate::miner::{ForgeExtras, AXEFORGE};
use crate::Engine;

const BASE: &str = "axemobile";
const MODES: [&str; 4] = ["Auto", "Full", "Eco", "Low"];

#[derive(Clone, PartialEq, Eq, Debug)]
struct Cfg {
    host: String,
    port: u16,
    user: String,
    pass: String,
    prefix: String,
    skip_own: bool,
}

fn cfg(e: &Engine) -> Option<Cfg> {
    if e.setting("ha_enabled") != "1" {
        return None;
    }
    let host = e.setting("mqtt_host").trim().to_string();
    if host.is_empty() {
        return None;
    }
    let prefix = e.setting("ha_prefix").trim().trim_matches('/').to_string();
    Some(Cfg {
        host,
        port: e.setting("mqtt_port").trim().parse().unwrap_or(1883),
        user: e.setting("mqtt_user").trim().to_string(),
        pass: e.setting("mqtt_pass"),
        prefix: if prefix.is_empty() { "homeassistant".into() } else { prefix },
        skip_own: e.setting("ha_skip_own") != "0",
    })
}

/// Connection state for the Integrations page.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Status {
    pub connected: bool,
    pub error: String,
    pub miners: usize,
    pub skipped: usize,
    pub since: i64,
}

fn name(m: &MinerRow) -> String {
    if m.name.is_empty() { m.ip.clone() } else { m.name.clone() }
}

fn fleet_device() -> Value {
    json!({"identifiers": ["axemobile"], "name": "AxeMobile", "manufacturer": "AxeMobile", "model": "Fleet", "sw_version": env!("CARGO_PKG_VERSION")})
}

fn miner_device(m: &MinerRow, fw: &str) -> Value {
    json!({
        "identifiers": [format!("axemobile_miner_{}", m.id)],
        "name": name(m),
        "manufacturer": if m.kind == AXEFORGE { "AxeForge" } else { "AxeOS" },
        "model": m.model,
        "sw_version": fw,
        "configuration_url": format!("http://{}/", m.ip),
        "via_device": "axemobile",
    })
}

/// (component, object id, config) for every entity of one miner.
fn miner_entities(m: &MinerRow, fw: &str, extras: &ForgeExtras) -> Vec<(&'static str, String, Value)> {
    let id = m.id;
    let st = format!("{BASE}/miner/{id}/state");
    let dev = miner_device(m, fw);
    let avail = json!([{"topic": format!("{BASE}/status")}, {"topic": st, "value_template": "{{ 'online' if value_json.online else 'offline' }}"}]);
    let mut out = vec![];
    let sensor = |key: &str, label: &str, unit: &str, class: &str, icon: &str, total: bool| {
        let mut c = json!({
            "name": label,
            "unique_id": format!("axemobile_{id}_{key}"),
            "object_id": format!("axemobile_{}_{key}", m.name.to_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "_")),
            "state_topic": st,
            "value_template": format!("{{{{ value_json.{key} }}}}"),
            "availability": avail,
            "availability_mode": "all",
            "device": dev,
        });
        if !unit.is_empty() {
            c["unit_of_measurement"] = json!(unit);
            c["state_class"] = json!(if total { "total_increasing" } else { "measurement" });
        }
        if !class.is_empty() {
            c["device_class"] = json!(class);
        }
        if !icon.is_empty() {
            c["icon"] = json!(icon);
        }
        ("sensor", key.to_string(), c)
    };
    out.push(sensor("hashrate", "Hashrate", "GH/s", "", "mdi:pickaxe", false));
    out.push(sensor("expected", "Expected hashrate", "GH/s", "", "mdi:pickaxe", false));
    out.push(sensor("temp", "Chip temperature", "°C", "temperature", "", false));
    out.push(sensor("vr_temp", "Regulator temperature", "°C", "temperature", "", false));
    out.push(sensor("power", "Power", "W", "power", "", false));
    out.push(sensor("wall_power", "Power at the wall", "W", "power", "", false));
    out.push(sensor("efficiency", "Efficiency", "J/TH", "", "mdi:lightning-bolt", false));
    out.push(sensor("vin", "Input voltage", "V", "voltage", "", false));
    out.push(sensor("freq", "Frequency", "MHz", "frequency", "", false));
    out.push(sensor("fan_pct", "Fan", "%", "", "mdi:fan", false));
    out.push(sensor("fan_rpm", "Fan speed", "rpm", "", "mdi:fan", false));
    out.push(sensor("uptime", "Uptime", "s", "duration", "", false));
    out.push(sensor("best", "Best share", "", "", "mdi:trophy", false));
    out.push(sensor("accepted", "Shares accepted", "", "", "mdi:check-circle", false));
    out.push(sensor("rejected", "Shares rejected", "", "", "mdi:close-circle", false));
    out.push(sensor("health", "Health score", "", "", "mdi:heart-pulse", false));
    out.push(sensor("availability", "Uptime 24 h", "%", "", "mdi:percent", false));
    out.push(sensor("mode_now", "Power mode now", "", "", "mdi:speedometer", false));
    out.push(sensor("problem", "Problem", "", "", "mdi:alert-circle-outline", false));
    // online needs to stay available while the miner is offline
    out.push((
        "binary_sensor",
        "online".into(),
        json!({
            "name": "Online",
            "unique_id": format!("axemobile_{id}_online"),
            "state_topic": st,
            "value_template": "{{ 'ON' if value_json.online else 'OFF' }}",
            "device_class": "connectivity",
            "availability_topic": format!("{BASE}/status"),
            "device": dev,
        }),
    ));
    let cmd = |what: &str| format!("{BASE}/miner/{id}/{what}/set");
    out.push(("button", "restart".into(), json!({"name": "Restart", "unique_id": format!("axemobile_{id}_restart"), "command_topic": cmd("restart"), "device_class": "restart", "availability": avail, "availability_mode": "all", "device": dev})));
    out.push(("button", "backup".into(), json!({"name": "Back up config", "unique_id": format!("axemobile_{id}_backup"), "command_topic": cmd("backup"), "icon": "mdi:content-save", "availability": avail, "availability_mode": "all", "device": dev})));
    out.push((
        "select",
        "mode".into(),
        json!({"name": "Power mode", "unique_id": format!("axemobile_{id}_mode"), "command_topic": cmd("mode"), "state_topic": st, "value_template": "{{ value_json.mode }}", "options": MODES, "icon": "mdi:speedometer", "availability_topic": format!("{BASE}/status"), "device": dev}),
    ));
    out.push((
        "update",
        "firmware".into(),
        json!({
            "name": "Firmware",
            "unique_id": format!("axemobile_{id}_firmware"),
            "state_topic": format!("{BASE}/miner/{id}/update"),
            "command_topic": cmd("install"),
            "payload_install": "install",
            "device_class": "firmware",
            "availability_topic": format!("{BASE}/status"),
            "device": dev,
        }),
    ));
    if m.kind == AXEFORGE {
        if extras.quiet_on.is_some() {
            out.push(("switch", "quiet".into(), json!({"name": "Quiet hours", "unique_id": format!("axemobile_{id}_quiet"), "command_topic": cmd("quiet"), "state_topic": st, "value_template": "{{ 'ON' if value_json.quiet else 'OFF' }}", "icon": "mdi:weather-night", "availability": avail, "availability_mode": "all", "device": dev})));
        }
        if extras.heater_on.is_some() {
            out.push(("switch", "heater".into(), json!({"name": "Heater mode", "unique_id": format!("axemobile_{id}_heater"), "command_topic": cmd("heater"), "state_topic": st, "value_template": "{{ 'ON' if value_json.heater else 'OFF' }}", "icon": "mdi:radiator", "availability": avail, "availability_mode": "all", "device": dev})));
        }
    }
    out
}

fn fleet_entities() -> Vec<(&'static str, String, Value)> {
    let st = format!("{BASE}/fleet/state");
    let dev = fleet_device();
    let avail = format!("{BASE}/status");
    let s = |key: &str, label: &str, unit: &str, class: &str, icon: &str| {
        let mut c = json!({"name": label, "unique_id": format!("axemobile_fleet_{key}"), "state_topic": st, "value_template": format!("{{{{ value_json.{key} }}}}"), "availability_topic": avail, "device": dev});
        if !unit.is_empty() {
            c["unit_of_measurement"] = json!(unit);
            c["state_class"] = json!("measurement");
        }
        if !class.is_empty() {
            c["device_class"] = json!(class);
        }
        if !icon.is_empty() {
            c["icon"] = json!(icon);
        }
        ("sensor", key.to_string(), c)
    };
    vec![
        s("hashrate", "Fleet hashrate", "GH/s", "", "mdi:pickaxe"),
        s("power", "Fleet power", "W", "power", ""),
        s("online", "Miners online", "", "", "mdi:server-network"),
        s("total", "Miners", "", "", "mdi:server"),
        s("needs_look", "Miners needing a look", "", "", "mdi:alert"),
        s("best", "Best share", "", "", "mdi:trophy"),
        s("price", "Electricity price", "/kWh", "", "mdi:cash"),
        (
            "switch",
            "recovery".into(),
            json!({"name": "Auto-recovery", "unique_id": "axemobile_fleet_recovery", "command_topic": format!("{BASE}/fleet/recovery/set"), "state_topic": st, "value_template": "{{ 'ON' if value_json.recovery else 'OFF' }}", "icon": "mdi:auto-fix", "availability_topic": avail, "device": dev}),
        ),
    ]
}

fn miner_state(e: &Engine, m: &MinerRow, extras: &ForgeExtras, h: Option<&crate::MinerHealth>) -> Value {
    let l = e.live_of(m.id);
    let s = l.snap.clone().unwrap_or_default();
    let on = l.online;
    let r = |x: Option<f64>, d: i32| x.filter(|_| on).map(|v| (v * 10f64.powi(d)).round() / 10f64.powi(d));
    let eff = match (l.power(), s.hashrate) {
        (Some(p), Some(h)) if h > 0.0 && on => Some(((p / (h / 1000.0)) * 10.0).round() / 10.0),
        _ => None,
    };
    let ov = e.setting(&format!("mode_override_{}", m.id));
    let mode = match ov.as_str() {
        "full" => "Full",
        "eco" => "Eco",
        "low" => "Low",
        _ => "Auto",
    };
    let now = e.auto.read().unwrap().get(&m.id).and_then(|a| a.mode).unwrap_or_default();
    let problem = h.and_then(|h| h.report.issues.iter().find(|i| i.level != crate::health::Level::Info)).map(|i| i.title.clone()).unwrap_or_else(|| "OK".into());
    json!({
        "online": on,
        "hashrate": r(s.hashrate, 1),
        "expected": r(s.expected, 1),
        "temp": r(s.temp, 1),
        "vr_temp": r(s.vr_temp, 1),
        "power": r(s.power, 1),
        "wall_power": l.wall.map(|w| (w * 10.0).round() / 10.0),
        "efficiency": eff,
        "vin": r(s.vin, 2),
        "freq": s.freq,
        "fan_pct": r(s.fan_pct, 0),
        "fan_rpm": r(s.fan_rpm, 0),
        "uptime": r(s.uptime, 0),
        "best": m.best_diff.max(s.best_diff.unwrap_or(0.0)).round(),
        "accepted": s.accepted,
        "rejected": s.rejected,
        "health": h.map(|h| h.report.score),
        "availability": h.and_then(|h| h.availability_24h).map(|a| (a * 1000.0).round() / 10.0),
        "mode": mode,
        "mode_now": format!("{now:?}"),
        "problem": problem,
        "quiet": extras.quiet_on.unwrap_or(false),
        "heater": extras.heater_on.unwrap_or(false),
    })
}

async fn publish(c: &AsyncClient, topic: &str, payload: String, retain: bool) {
    if let Err(x) = c.publish(topic, QoS::AtLeastOnce, retain, payload.into_bytes()).await {
        tracing::debug!("mqtt publish {topic}: {x}");
    }
}

async fn announce(c: &AsyncClient, prefix: &str, list: &[(MinerRow, String, ForgeExtras)]) {
    for (comp, oid, conf) in fleet_entities() {
        publish(c, &format!("{prefix}/{comp}/axemobile_fleet/{oid}/config"), conf.to_string(), true).await;
    }
    for (m, fw, ex) in list {
        for (comp, oid, conf) in miner_entities(m, fw, ex) {
            publish(c, &format!("{prefix}/{comp}/axemobile_{}/{oid}/config", m.id), conf.to_string(), true).await;
        }
    }
}

/// Removes a miner's entities from Home Assistant (empty retained configs).
async fn forget(c: &AsyncClient, prefix: &str, m: &MinerRow) {
    for (comp, oid, _) in miner_entities(m, "", &ForgeExtras { quiet_on: Some(false), heater_on: Some(false), ..Default::default() }) {
        publish(c, &format!("{prefix}/{comp}/axemobile_{}/{oid}/config", m.id), String::new(), true).await;
    }
}

async fn command(e: &Arc<Engine>, topic: &str, payload: &str) {
    let parts: Vec<&str> = topic.split('/').collect();
    // axemobile/fleet/recovery/set
    if parts.len() == 4 && parts[1] == "fleet" && parts[2] == "recovery" {
        let _ = e.db.set_setting("ar_enabled", if payload.eq_ignore_ascii_case("ON") { "1" } else { "0" });
        return;
    }
    // axemobile/miner/<id>/<what>/set
    if parts.len() != 5 || parts[1] != "miner" {
        return;
    }
    let Ok(id) = parts[2].parse::<i64>() else { return };
    let Ok(Some(m)) = e.db.miner(id) else { return };
    let n = name(&m);
    match parts[3] {
        "restart" => {
            if e.restart(&m).await.is_ok() {
                let _ = e.db.add_event(Some(id), "restart", &format!("Restart sent to {n} from Home Assistant"));
            }
        }
        "backup" => {
            let _ = crate::backup::take(e, &m, "Home Assistant").await;
        }
        "mode" => {
            let v = match payload.trim() {
                "Full" => "full",
                "Eco" => "eco",
                "Low" => "low",
                _ => "",
            };
            let _ = e.db.set_setting(&format!("mode_override_{id}"), v);
            // apply at once instead of waiting for the next round
            crate::automation::tick(e).await;
        }
        "quiet" | "heater" if m.kind == AXEFORGE => {
            let key = if parts[3] == "quiet" { "quieton" } else { "heateron" };
            let on = payload.eq_ignore_ascii_case("ON");
            if e.client.forge_set(&m.ip, &m.session, &json!({ key: on })).await.is_ok() {
                let what = if parts[3] == "quiet" { "quiet hours" } else { "heater mode" };
                let _ = e.db.add_event(Some(id), "config", &format!("{n}: {what} {} from Home Assistant", if on { "on" } else { "off" }));
            }
        }
        "install" => {
            if let Err(x) = crate::ota::start(e, &m).await {
                let _ = e.db.add_event(Some(id), "config", &format!("{n}: firmware update not started: {x}"));
            }
        }
        _ => {}
    }
}

/// One connection, until it drops or the settings change.
async fn session(e: &Arc<Engine>, c: &Cfg) -> anyhow::Result<()> {
    let mut opts = MqttOptions::new(format!("axemobile-{}", &crate::auth::new_session()[..8]), c.host.clone(), c.port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_max_packet_size(256 * 1024, 256 * 1024);
    if !c.user.is_empty() {
        opts.set_credentials(c.user.clone(), c.pass.clone());
    }
    opts.set_last_will(LastWill::new(format!("{BASE}/status"), "offline", QoS::AtLeastOnce, true));
    let (client, mut ev) = AsyncClient::new(opts, 200);
    let mut tick = tokio::time::interval(Duration::from_secs(15));
    let mut announced: HashMap<i64, (String, String)> = HashMap::new();
    let mut extras: HashMap<i64, (i64, ForgeExtras)> = HashMap::new();
    let mut connected = false;
    loop {
        tokio::select! {
            r = ev.poll() => match r? {
                Event::Incoming(Packet::ConnAck(_)) => {
                    connected = true;
                    announced.clear();
                    client.subscribe(format!("{BASE}/+/+/+/set"), QoS::AtLeastOnce).await?;
                    client.subscribe(format!("{BASE}/fleet/+/set"), QoS::AtLeastOnce).await?;
                    client.subscribe(format!("{}/status", c.prefix), QoS::AtLeastOnce).await?;
                    publish(&client, &format!("{BASE}/status"), "online".into(), true).await;
                    let mut st = e.ha.write().unwrap();
                    st.connected = true;
                    st.error.clear();
                    st.since = db::now();
                    tick.reset_immediately();
                }
                Event::Incoming(Packet::Publish(p)) => {
                    let payload = String::from_utf8_lossy(&p.payload).to_string();
                    if p.topic == format!("{}/status", c.prefix) {
                        // Home Assistant restarted: announce everything again
                        if payload == "online" {
                            announced.clear();
                            tick.reset_immediately();
                        }
                    } else {
                        command(e, &p.topic, &payload).await;
                        tick.reset_immediately();
                    }
                }
                _ => {}
            },
            _ = tick.tick() => {
                if cfg(e).as_ref() != Some(c) {
                    publish(&client, &format!("{BASE}/status"), "offline".into(), true).await;
                    let _ = client.disconnect().await;
                    return Ok(());
                }
                if !connected {
                    continue;
                }
                let now = db::now();
                let miners = e.db.miners().unwrap_or_default();
                // AxeForge extras every 5 minutes
                for m in miners.iter().filter(|m| m.kind == AXEFORGE && e.live_of(m.id).online) {
                    if extras.get(&m.id).is_none_or(|(t, _)| now - t > 300) {
                        let ex = e.client.forge_extras(&m.ip, &m.session).await.unwrap_or_default();
                        extras.insert(m.id, (now, ex));
                    }
                }
                let health: HashMap<i64, crate::MinerHealth> = e.health().into_iter().map(|h| (h.id, h)).collect();
                let mut list = vec![];
                let mut skipped = 0;
                for m in &miners {
                    let ex = extras.get(&m.id).map(|x| x.1.clone()).unwrap_or_default();
                    if c.skip_own && ex.mqtt_on == Some(true) {
                        skipped += 1;
                        continue;
                    }
                    let fw = e.live_of(m.id).snap.map(|s| s.version).unwrap_or_default();
                    list.push((m.clone(), fw, ex));
                }
                // (re)announce when the list, a name or a firmware changed
                let want: HashMap<i64, (String, String)> = list.iter().map(|(m, fw, ex)| (m.id, (format!("{}|{}|{:?}{:?}", name(m), m.model, ex.quiet_on.is_some(), ex.heater_on.is_some()), fw.clone()))).collect();
                if want != announced {
                    for (id, _) in announced.iter().filter(|(id, _)| !want.contains_key(id)) {
                        let gone = MinerRow { id: *id, ..Default::default() };
                        forget(&client, &c.prefix, &gone).await;
                    }
                    announce(&client, &c.prefix, &list).await;
                    announced = want;
                }
                for (m, _, ex) in &list {
                    publish(&client, &format!("{BASE}/miner/{}/state", m.id), miner_state(e, m, ex, health.get(&m.id)).to_string(), false).await;
                    let h = health.get(&m.id);
                    let installed = h.map(|h| h.firmware.clone()).unwrap_or_default();
                    let upd = h.and_then(|h| h.update.clone());
                    let body = json!({
                        "installed_version": installed,
                        "latest_version": upd.as_ref().map(|u| u.latest.clone()).unwrap_or(installed.clone()),
                        "release_url": upd.as_ref().map(|u| u.url.clone()),
                        "in_progress": e.ota.read().unwrap().get(&m.id).is_some_and(|o| o.running),
                    });
                    publish(&client, &format!("{BASE}/miner/{}/update", m.id), body.to_string(), true).await;
                }
                let f = e.fleet();
                let price = e.price.read().unwrap().as_ref().map(|p| p.value);
                let fleet = json!({
                    "hashrate": (f.hashrate * 10.0).round() / 10.0,
                    "power": (f.power * 10.0).round() / 10.0,
                    "online": f.online,
                    "total": f.total,
                    "needs_look": health.values().filter(|h| h.report.level != crate::health::Level::Info).count(),
                    "best": f.best_diff.round(),
                    "price": price,
                    "recovery": e.setting("ar_enabled") == "1",
                });
                publish(&client, &format!("{BASE}/fleet/state"), fleet.to_string(), false).await;
                let mut st = e.ha.write().unwrap();
                st.miners = list.len();
                st.skipped = skipped;
            }
        }
    }
}

pub async fn run(e: Arc<Engine>) {
    loop {
        match cfg(&e) {
            None => {
                *e.ha.write().unwrap() = Status::default();
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
            Some(c) => {
                if let Err(x) = session(&e, &c).await {
                    {
                        let mut st = e.ha.write().unwrap();
                        st.connected = false;
                        st.error = x.to_string();
                    }
                    tracing::warn!("mqtt: {x}");
                    tokio::time::sleep(Duration::from_secs(15)).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_shapes() {
        let m = MinerRow { id: 7, ip: "10.0.0.7".into(), name: "Gamma 1".into(), kind: "axeos".into(), model: "Bitaxe 601".into(), ..Default::default() };
        let ents = miner_entities(&m, "v2.9.0", &ForgeExtras::default());
        assert!(ents.iter().any(|(c, k, _)| *c == "sensor" && k == "hashrate"));
        assert!(ents.iter().any(|(c, _, _)| *c == "update"));
        // AxeOS miners get no AxeForge switches
        assert!(!ents.iter().any(|(c, _, _)| *c == "switch"));
        let (_, _, conf) = ents.iter().find(|(_, k, _)| k == "hashrate").unwrap();
        assert_eq!(conf["value_template"], "{{ value_json.hashrate }}");
        assert_eq!(conf["device"]["identifiers"][0], "axemobile_miner_7");
        assert_eq!(conf["object_id"], "axemobile_gamma_1_hashrate");
        let f = MinerRow { kind: "axeforge".into(), ..m };
        let ex = ForgeExtras { quiet_on: Some(false), heater_on: Some(true), ..Default::default() };
        assert_eq!(miner_entities(&f, "1.5.1", &ex).iter().filter(|(c, _, _)| *c == "switch").count(), 2);
    }
}
