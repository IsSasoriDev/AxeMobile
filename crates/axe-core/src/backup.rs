//! Miner config backups: a copy of a miner's pools and tuning that can be
//! put back after a reflash, or copied onto another miner. Miners never
//! hand out pool passwords, so a restore leaves the passwords as they are.

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

use crate::db::MinerRow;
use crate::miner::{PoolConfig, Tuning};
use crate::Engine;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub kind: String,
    pub model: String,
    pub pools: Option<PoolConfig>,
    pub tuning: Option<Tuning>,
}

fn name(m: &MinerRow) -> String {
    if m.name.is_empty() { m.ip.clone() } else { m.name.clone() }
}

/// Reads the miner and stores a backup. Returns its id.
pub async fn take(e: &Engine, m: &MinerRow, note: &str) -> Result<i64> {
    let pools = e.client.pools(&m.ip, &m.kind, &m.session).await.ok();
    let mut tuning = e.client.tuning(&m.ip, &m.kind, &m.session).await.ok();
    if pools.is_none() && tuning.is_none() {
        bail!("{} didn't answer", name(m));
    }
    // a backup taken while a power schedule runs should hold the real settings
    if let Ok(base) = serde_json::from_str::<Tuning>(&e.setting(&format!("sched_base_{}", m.id))) {
        tuning = Some(base);
    }
    if let Some(t) = tuning.as_mut() {
        t.limits = None;
        t.needs_restart = false;
    }
    let snap = Snapshot { kind: m.kind.clone(), model: m.model.clone(), pools, tuning };
    e.db.add_backup(m.id, note, &serde_json::to_string(&snap)?)
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct What {
    #[serde(default = "yes")]
    pub pools: bool,
    #[serde(default = "yes")]
    pub tuning: bool,
}

fn yes() -> bool {
    true
}

impl Default for What {
    fn default() -> Self {
        Self { pools: true, tuning: true }
    }
}

/// Writes a backup onto `target` (the miner it came from, or another one).
/// Tuning only goes to a miner of the same model.
pub async fn restore(e: &Engine, backup_id: i64, target: &MinerRow, what: What) -> Result<String> {
    let b = e.db.backup(backup_id)?.ok_or_else(|| anyhow!("no such backup"))?;
    let snap: Snapshot = serde_json::from_str(&b.data)?;
    let mut done = vec![];
    if what.pools {
        if let Some(mut p) = snap.pools.clone() {
            for x in &mut p.pools {
                x.pass.clear();
                x.connected = None;
            }
            // AxeForge's split/failover mode means nothing to AxeOS
            if target.kind != snap.kind {
                p.mode.clear();
            }
            e.client.set_pools(&target.ip, &target.kind, &target.session, &p).await?;
            done.push("pools");
        }
    }
    let same_model = !snap.model.is_empty() && snap.model == target.model;
    if what.tuning {
        if let Some(t) = snap.tuning.clone() {
            if !same_model {
                bail!("tuning is only copied between miners of the same model ({} vs {})", snap.model, target.model);
            }
            if let Some(l) = e.client.tuning(&target.ip, &target.kind, &target.session).await?.limits {
                if let (Some(f), Some(max)) = (t.freq, l.max_freq) {
                    if f > max {
                        bail!("{f} MHz is above this board's limit of {max} MHz");
                    }
                }
            }
            e.client.set_tuning(&target.ip, &target.kind, &target.session, &t).await?;
            done.push("tuning");
        }
    }
    if done.is_empty() {
        bail!("nothing to restore in that backup");
    }
    let from = if b.miner_id == target.id { "its backup".to_string() } else { "another miner's backup".to_string() };
    let _ = e.db.add_event(Some(target.id), "config", &format!("{} restored from {from} ({})", name(target), done.join(" and ")));
    Ok(if target.kind == crate::miner::AXEOS { format!("Restored {}. Restart the miner to apply.", done.join(" and ")) } else { format!("Restored {}.", done.join(" and ")) })
}
