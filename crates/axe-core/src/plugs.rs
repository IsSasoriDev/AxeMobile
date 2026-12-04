//! Smart plugs: the power a miner really draws at the wall.
//!
//! Two ways to read a plug:
//!
//! * **Matter**, through a Matter Server (`python-matter-server`, the one
//!   Home Assistant runs) over its websocket API. AxeMobile reads the plug's
//!   Electrical Power Measurement cluster (0x0090, ActivePower, in mW) and
//!   Electrical Energy Measurement cluster (0x0091, CumulativeEnergyImported,
//!   in mWh). It can also pair a new plug with its Matter code. AxeMobile is
//!   not a Matter controller itself: pairing needs a fabric, certificates and
//!   IPv6 / mDNS on the host, which the Matter Server already does well.
//! * **Tapo direct**, for TP-Link Tapo energy plugs (P110, P110M, P115…),
//!   over the LAN with the plug's own local API (KLAP). It needs the Tapo
//!   account email and password, which the plug checks locally. No extra
//!   software, so it's the fallback when there's no Matter Server.
//!
//! Both work wherever the engine runs: the Windows, macOS and Linux app and
//! the Umbrel / Docker server.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use futures::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use crate::db::Plug;

pub const MATTER: &str = "matter";
pub const TAPO: &str = "tapo";

/// Electrical Power Measurement / Electrical Energy Measurement.
const EPM: u32 = 0x0090;
const EPM_ACTIVE_POWER: u32 = 0x0008;
const EEM: u32 = 0x0091;
const EEM_CUMULATIVE_IMPORTED: u32 = 0x0001;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Reading {
    /// watts at the outlet
    pub watts: Option<f64>,
    /// energy counter of the plug, kWh (Matter: since it was set up;
    /// Tapo: today)
    pub energy_kwh: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PlugLive {
    pub online: bool,
    pub watts: Option<f64>,
    pub energy_kwh: Option<f64>,
    pub error: String,
    pub last_seen: i64,
}

// ------------------------------------------------------------------ Matter

/// One request to a Matter Server and its answer.
async fn matter_call(url: &str, command: &str, args: Value) -> Result<Value> {
    let (mut ws, _) = tokio::time::timeout(Duration::from_secs(8), tokio_tungstenite::connect_async(url))
        .await
        .map_err(|_| anyhow!("the Matter Server at {url} didn't answer"))??;
    let id = format!("axe-{}", crate::db::now());
    ws.send(Message::Text(json!({"message_id": id, "command": command, "args": args}).to_string().into())).await?;
    // the server greets with server_info first, then sends events; wait for our answer
    let deadline = tokio::time::Instant::now() + Duration::from_secs(if command == "commission_with_code" { 180 } else { 15 });
    loop {
        let msg = tokio::time::timeout_at(deadline, ws.next()).await.map_err(|_| anyhow!("the Matter Server took too long"))?;
        let Some(msg) = msg else { bail!("the Matter Server closed the connection") };
        let Message::Text(t) = msg? else { continue };
        let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
        if v.get("message_id").and_then(|m| m.as_str()) != Some(id.as_str()) {
            continue;
        }
        let _ = ws.close(None).await;
        if let Some(code) = v.get("error_code") {
            bail!("{}", v.get("details").and_then(|d| d.as_str()).map(String::from).unwrap_or_else(|| format!("Matter Server error {code}")));
        }
        return Ok(v.get("result").cloned().unwrap_or(Value::Null));
    }
}

/// Attribute values of a node, keyed "endpoint/cluster/attribute".
fn attributes(node: &Value) -> HashMap<String, Value> {
    node.get("attributes").and_then(|a| a.as_object()).map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
}

/// The endpoint that has a power reading, if any.
pub fn power_endpoint(node: &Value) -> Option<u32> {
    let mut eps: Vec<u32> = attributes(node)
        .keys()
        .filter_map(|k| {
            let p: Vec<&str> = k.split('/').collect();
            (p.len() == 3 && p[1] == EPM.to_string() && p[2] == EPM_ACTIVE_POWER.to_string()).then(|| p[0].parse().ok()).flatten()
        })
        .collect();
    eps.sort();
    eps.first().copied()
}

/// CumulativeEnergyImported is an EnergyMeasurementStruct; field 0 is the energy in mWh.
fn energy_mwh(v: &Value) -> Option<f64> {
    match v {
        Value::Object(o) => o.get("0").or_else(|| o.get("energy")).and_then(|x| x.as_f64()),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

/// Reads one Matter plug's power and energy from the server's live copy of the node.
pub fn matter_reading(node: &Value, endpoint: u32) -> Reading {
    let a = attributes(node);
    let watts = a.get(&format!("{endpoint}/{EPM}/{EPM_ACTIVE_POWER}")).and_then(|v| v.as_f64()).map(|mw| mw / 1000.0);
    let energy_kwh = a.get(&format!("{endpoint}/{EEM}/{EEM_CUMULATIVE_IMPORTED}")).and_then(energy_mwh).map(|mwh| mwh / 1e6);
    Reading { watts, energy_kwh }
}

pub async fn matter_read(server: &str, node_id: i64, endpoint: u32) -> Result<Reading> {
    let node = matter_call(server, "get_node", json!({"node_id": node_id})).await?;
    if node.get("available").and_then(|a| a.as_bool()) == Some(false) {
        bail!("the Matter Server can't reach the plug");
    }
    let r = matter_reading(&node, endpoint);
    if r.watts.is_none() {
        bail!("the plug has no power reading on endpoint {endpoint}");
    }
    Ok(r)
}

/// Nodes on the Matter Server that measure power: (node id, endpoint, label).
pub async fn matter_list(server: &str) -> Result<Vec<(i64, u32, String)>> {
    let nodes = matter_call(server, "get_nodes", json!({})).await?;
    let mut out = vec![];
    for n in nodes.as_array().into_iter().flatten() {
        let Some(id) = n.get("node_id").and_then(|x| x.as_i64()) else { continue };
        let Some(ep) = power_endpoint(n) else { continue };
        let a = attributes(n);
        // Basic Information: 0x0028; VendorName 0x0001, ProductName 0x0003, NodeLabel 0x0005
        let s = |attr: u32| a.get(&format!("0/40/{attr}")).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let label = [s(5), format!("{} {}", s(1), s(3)).trim().to_string()].into_iter().find(|x| !x.is_empty()).unwrap_or_else(|| format!("Node {id}"));
        out.push((id, ep, label));
    }
    Ok(out)
}

/// Pairs a plug with the Matter Server from its setup code (the 11-digit
/// manual code or the "MT:" QR text). For a plug that's already in another
/// app, make a new code there with "share" / "add to another ecosystem".
pub async fn matter_pair(server: &str, code: &str) -> Result<i64> {
    let node = matter_call(server, "commission_with_code", json!({"code": code.trim(), "network_only": true})).await?;
    node.get("node_id").and_then(|x| x.as_i64()).ok_or_else(|| anyhow!("the Matter Server didn't return the new plug"))
}

// ------------------------------------------------------------------ Tapo

/// Logged-in Tapo handlers, so the plug isn't asked to log in on every read.
pub type TapoCache = tokio::sync::Mutex<HashMap<i64, tapo::PlugEnergyMonitoringHandler>>;

pub async fn tapo_read(cache: &TapoCache, p: &Plug) -> Result<Reading> {
    let mut map = cache.lock().await;
    if !map.contains_key(&p.id) {
        let h = tokio::time::timeout(Duration::from_secs(10), tapo::ApiClient::new(p.user.clone(), p.pass.clone()).p110(p.address.clone()))
            .await
            .map_err(|_| anyhow!("the plug didn't answer"))?
            .map_err(|e| anyhow!("Tapo login failed: {e}"))?;
        map.insert(p.id, h);
    }
    let h = map.get(&p.id).expect("just inserted");
    let r = tokio::time::timeout(Duration::from_secs(8), h.get_energy_usage()).await;
    match r {
        Ok(Ok(u)) => Ok(Reading {
            // milliwatts; older firmware leaves it out, then ask for it separately
            watts: match u.current_power {
                Some(mw) => Some(mw as f64 / 1000.0),
                None => h.get_current_power().await.ok().map(|c| c.current_power as f64),
            },
            energy_kwh: Some(u.today_energy as f64 / 1000.0),
        }),
        Ok(Err(e)) => {
            // a stale session: log in again next time
            map.remove(&p.id);
            Err(anyhow!("Tapo: {e}"))
        }
        Err(_) => {
            map.remove(&p.id);
            Err(anyhow!("the plug didn't answer"))
        }
    }
}

/// Reads any plug.
pub async fn read(cache: &TapoCache, p: &Plug) -> Result<Reading> {
    match p.kind.as_str() {
        MATTER => matter_read(&p.address, p.node, p.endpoint as u32).await,
        TAPO => tapo_read(cache, p).await,
        k => bail!("unknown plug type {k}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node as python-matter-server sends it, trimmed to what matters.
    fn node() -> Value {
        json!({
            "node_id": 7,
            "available": true,
            "attributes": {
                "0/40/1": "TP-Link",
                "0/40/3": "P110M",
                "0/40/5": "",
                "1/6/0": true,
                "1/144/8": 97500,
                "1/145/1": {"0": 12345678, "1": null, "2": null}
            }
        })
    }

    #[test]
    fn reads_power_and_energy() {
        let n = node();
        assert_eq!(power_endpoint(&n), Some(1));
        let r = matter_reading(&n, 1);
        assert_eq!(r.watts, Some(97.5));
        assert!((r.energy_kwh.unwrap() - 12.345678).abs() < 1e-9);
        // wrong endpoint: nothing
        assert_eq!(matter_reading(&n, 2).watts, None);
        // a plug without energy measurement still gives watts
        let mut n2 = n.clone();
        n2["attributes"].as_object_mut().unwrap().remove("1/145/1");
        assert_eq!(matter_reading(&n2, 1).energy_kwh, None);
    }

    #[tokio::test]
    async fn talks_to_a_matter_server() {
        // a stand-in Matter Server: greets with server_info, answers get_node and get_nodes
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
                    ws.send(Message::Text(json!({"fabric_id": 1, "schema_version": 11}).to_string().into())).await.unwrap();
                    while let Some(Ok(Message::Text(t))) = ws.next().await {
                        let req: Value = serde_json::from_str(&t).unwrap();
                        let id = req["message_id"].clone();
                        // an unrelated event first, like the real server sends
                        ws.send(Message::Text(json!({"event": "attribute_updated", "data": [7, "1/144/8", 97000]}).to_string().into())).await.unwrap();
                        let result = match req["command"].as_str().unwrap() {
                            "get_node" => node(),
                            "get_nodes" => json!([node(), {"node_id": 8, "attributes": {"1/6/0": true}}]),
                            _ => {
                                ws.send(Message::Text(json!({"message_id": id, "error_code": 9, "details": "nope"}).to_string().into())).await.unwrap();
                                continue;
                            }
                        };
                        ws.send(Message::Text(json!({"message_id": id, "result": result}).to_string().into())).await.unwrap();
                    }
                });
            }
        });
        let url = format!("ws://{addr}/ws");
        let r = matter_read(&url, 7, 1).await.unwrap();
        assert_eq!(r.watts, Some(97.5));
        let list = matter_list(&url).await.unwrap();
        assert_eq!(list, vec![(7, 1, "TP-Link P110M".to_string())]);
        let e = matter_pair(&url, "34970112332").await.unwrap_err().to_string();
        assert_eq!(e, "nope");
        assert!(matter_read("ws://127.0.0.1:1/ws", 7, 1).await.is_err());
    }
}
