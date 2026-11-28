//! Miner firmware updates, by firmware rather than by board:
//!
//! * AxeForge (any board, Bitaxe included): the miner's own updater does it
//!   (`POST /api/update`), so the right file for the board is its business.
//! * Stock Bitaxe firmware (bitaxeorg/ESP-Miner): one `esp-miner.bin` for every
//!   Bitaxe board, plus `www.bin` when a release still ships one.
//! * Stock NerdAxe / NerdQAxe firmware (shufps): one file per board,
//!   `esp-miner-<model>.bin`, matched to the model the miner reports. No
//!   exact match, no update.
//!
//! Several miners update one after another; each has to come back mining
//! on the new version before the next one starts.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::Value;

use crate::db::{self, MinerRow};
use crate::firmware;
use crate::miner::{AXEFORGE, AXEOS};
use crate::Engine;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub running: bool,
    pub step: String,
    pub error: String,
    pub from: String,
    pub to: String,
    pub started: i64,
    pub finished: i64,
}

fn name(m: &MinerRow) -> String {
    if m.name.is_empty() { m.ip.clone() } else { m.name.clone() }
}

fn set(e: &Engine, id: i64, f: impl FnOnce(&mut Progress)) {
    let mut map = e.ota.write().unwrap();
    f(map.entry(id).or_default());
}

/// The files to send to a stock-firmware miner: (www.bin?, firmware).
async fn assets(e: &Engine, repo: &str, model: &str) -> Result<(Option<String>, String, String)> {
    let v: Value = e
        .client
        .http()
        .get(format!("https://api.github.com/repos/{repo}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .json()
        .await?;
    let tag = v.get("tag_name").and_then(|t| t.as_str()).unwrap_or("").to_string();
    let list: Vec<(String, String)> = v
        .get("assets")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a.get("name")?.as_str()?.to_string(), a.get("browser_download_url")?.as_str()?.to_string())))
        .collect();
    let find = |want: &str| list.iter().find(|(n, _)| n.eq_ignore_ascii_case(want)).map(|(_, u)| u.clone());
    let www = find("www.bin");
    let fw = if repo == firmware::REPOS[1] {
        find("esp-miner.bin").ok_or_else(|| anyhow!("{tag} has no esp-miner.bin"))?
    } else {
        // shufps: esp-miner-<model>.bin; never a factory image
        let want = format!("esp-miner-{}.bin", model.trim());
        find(&want).ok_or_else(|| anyhow!("{tag} has no {want}, so AxeMobile can't tell which file fits this board"))?
    };
    Ok((www, fw, tag))
}

async fn upload(e: &Engine, ip: &str, path: &str, url: &str) -> Result<()> {
    let bin = e.client.http().get(url).timeout(Duration::from_secs(120)).send().await?.error_for_status()?.bytes().await?;
    if bin.len() < 100_000 {
        bail!("the download from GitHub looks wrong ({} bytes)", bin.len());
    }
    let r = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()?
        .post(format!("http://{ip}{path}"))
        .header("Content-Type", "application/octet-stream")
        .body(bin)
        .send()
        .await?;
    if !r.status().is_success() {
        bail!("the miner said {} {}", r.status().as_u16(), r.text().await.unwrap_or_default().chars().take(120).collect::<String>());
    }
    Ok(())
}

/// Waits until the miner answers on a different version than `from` and is
/// hashing. Up to 10 minutes.
async fn wait_back(e: &Engine, m: &MinerRow, from: &str) -> Result<String> {
    tokio::time::sleep(Duration::from_secs(20)).await;
    for _ in 0..58 {
        tokio::time::sleep(Duration::from_secs(10)).await;
        if let Ok(s) = e.client.snapshot(&m.ip, &m.kind, &m.session).await {
            if !s.version.is_empty() && s.version != from && s.hashrate.unwrap_or(0.0) > 0.0 {
                return Ok(s.version);
            }
        }
    }
    bail!("it didn't come back mining on a new version within 10 minutes")
}

async fn update_one(e: &Engine, m: &MinerRow) -> Result<String> {
    let live = e.live_of(m.id);
    let snap = live.snap.clone().filter(|_| live.online).ok_or_else(|| anyhow!("it's offline"))?;
    let upd = e.update_for(m, Some(&snap)).ok_or_else(|| anyhow!("it's already on the newest firmware AxeMobile knows of"))?;
    set(e, m.id, |p| {
        p.from = upd.current.clone();
        p.to = upd.latest.clone();
    });
    if m.kind == AXEFORGE {
        set(e, m.id, |p| p.step = "asking the miner to update itself".into());
        // make sure the miner has seen the release, then install it
        let _ = e.client.http().post(format!("http://{}/api/update", m.ip)).header("X-AxeForge", "1").header("X-AxeForge-Session", &m.session).body("check").send().await;
        tokio::time::sleep(Duration::from_secs(15)).await;
        let r = e.client.http().post(format!("http://{}/api/update", m.ip)).header("X-AxeForge", "1").header("X-AxeForge-Session", &m.session).body("install").send().await?;
        if !r.status().is_success() {
            bail!("{}", r.text().await.unwrap_or_default());
        }
    } else if m.kind == AXEOS {
        let model = if snap.model.is_empty() { m.model.clone() } else { snap.model.clone() };
        let repo = firmware::repo_for(&m.kind, &model);
        set(e, m.id, |p| p.step = "downloading from GitHub".into());
        let (www, fw, _) = assets(e, repo, &model).await?;
        if let Some(w) = www {
            set(e, m.id, |p| p.step = "sending the web page (www.bin)".into());
            upload(e, &m.ip, "/api/system/OTAWWW", &w).await?;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        set(e, m.id, |p| p.step = "sending the firmware".into());
        upload(e, &m.ip, "/api/system/OTA", &fw).await?;
    } else {
        bail!("unknown firmware");
    }
    if let Some(l) = e.live.write().unwrap().get_mut(&m.id) {
        l.restart_sent = db::now();
    }
    set(e, m.id, |p| p.step = "waiting for it to come back".into());
    wait_back(e, m, &upd.current).await
}

/// Starts updating one miner in the background.
pub async fn start(e: &Arc<Engine>, m: &MinerRow) -> Result<()> {
    start_many(e, vec![m.id]).await
}

/// Updates several miners, one after another. Stops at the first failure so
/// a bad release doesn't take down the whole fleet.
pub async fn start_many(e: &Arc<Engine>, ids: Vec<i64>) -> Result<()> {
    if e.ota.read().unwrap().values().any(|p| p.running) {
        bail!("an update is already running");
    }
    for id in &ids {
        set(e, *id, |p| {
            *p = Progress { running: true, step: "waiting its turn".into(), started: db::now(), ..Default::default() };
        });
    }
    let e = e.clone();
    tokio::spawn(async move {
        let mut stop = false;
        for id in ids {
            let Ok(Some(m)) = e.db.miner(id) else { continue };
            let n = name(&m);
            if stop {
                set(&e, id, |p| {
                    p.running = false;
                    p.step = "skipped".into();
                    p.error = "an earlier miner failed, so the rest were left alone".into();
                });
                continue;
            }
            let r = update_one(&e, &m).await;
            set(&e, id, |p| {
                p.running = false;
                p.finished = db::now();
                match &r {
                    Ok(v) => p.step = format!("done, now on {v}"),
                    Err(x) => {
                        p.step = "failed".into();
                        p.error = x.to_string();
                    }
                }
            });
            match r {
                Ok(v) => {
                    let _ = e.db.add_event(Some(id), "config", &format!("{n} updated to firmware {v}"));
                }
                Err(x) => {
                    stop = true;
                    let _ = e.db.add_event(Some(id), "fault", &format!("{n}: firmware update failed: {x}"));
                }
            }
        }
    });
    Ok(())
}
