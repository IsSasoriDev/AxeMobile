//! Efficiency tuner: tries a few clock / core-voltage pairs around a miner's
//! current setting, measures each one, and reports which gives the best J/TH
//! while staying stable. Works on AxeOS (Bitaxe, NerdAxe) and AxeForge alike.
//! The miner's own setting is always put back at the end; applying a result
//! is a separate step.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::Serialize;

use crate::db::{self, MinerRow};
use crate::miner::{Tuning, AXEOS};
use crate::Engine;

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub freq: f64,
    pub mv: f64,
    /// GH/s, average while measuring
    pub hashrate: Option<f64>,
    pub power: Option<f64>,
    pub efficiency: Option<f64>,
    pub temp: Option<f64>,
    pub stable: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub miner_id: i64,
    pub name: String,
    pub running: bool,
    pub step: usize,
    pub steps: Vec<Step>,
    pub status: String,
    pub started: i64,
    pub finished: i64,
    pub base_freq: f64,
    pub base_mv: f64,
    /// index of the best stable step
    pub best: Option<usize>,
    #[serde(skip)]
    pub stop: bool,
}

/// The pairs to try: voltage steps of 20 mV down from the current setting,
/// and clocks of 85%, 92% and 100% of it. With `quick`, a smaller set.
pub fn grid(freq: f64, mv: f64, min_mv: f64, max_freq: f64, quick: bool) -> Vec<(f64, f64)> {
    let mvs: Vec<f64> = if quick { vec![mv, mv - 20.0] } else { vec![mv, mv - 20.0, mv - 40.0] };
    let fs: Vec<f64> = if quick { vec![1.0, 0.92] } else { vec![1.0, 0.92, 0.85] };
    let mut out = vec![];
    for v in mvs.iter().filter(|v| **v >= min_mv) {
        for k in &fs {
            let f = (freq * k / 5.0).round() * 5.0;
            if f >= 100.0 && f <= max_freq {
                out.push((f, *v));
            }
        }
    }
    out
}

fn name(m: &MinerRow) -> String {
    if m.name.is_empty() { m.ip.clone() } else { m.name.clone() }
}

fn update(e: &Engine, f: impl FnOnce(&mut Run)) {
    if let Some(r) = e.tuner.write().unwrap().as_mut() {
        f(r);
    }
}

fn stopped(e: &Engine) -> bool {
    e.tuner.read().unwrap().as_ref().is_none_or(|r| r.stop)
}

async fn set(e: &Engine, m: &MinerRow, t: &Tuning) -> Result<()> {
    e.client.set_tuning(&m.ip, &m.kind, &m.session, t).await?;
    if m.kind == AXEOS {
        e.restart(m).await?;
    } else if let Some(l) = e.live.write().unwrap().get_mut(&m.id) {
        // AxeForge restarts its chips on a clock change; don't count it as a crash
        l.restart_sent = db::now();
    }
    Ok(())
}

/// Measures the current setting: waits for it to settle, then averages
/// `secs` of readings straight from the miner.
async fn measure(e: &Engine, m: &MinerRow, settle: u64, secs: u64, alert: f64) -> Step {
    let mut s = Step { freq: 0.0, mv: 0.0, hashrate: None, power: None, efficiency: None, temp: None, stable: false, note: String::new() };
    tokio::time::sleep(Duration::from_secs(settle)).await;
    let (mut hs, mut ps, mut ts, mut exp) = (vec![], vec![], vec![], 0.0f64);
    let rounds = secs / 10;
    for _ in 0..rounds {
        if stopped(e) {
            s.note = "stopped".into();
            return s;
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
        let Ok(snap) = e.client.snapshot(&m.ip, &m.kind, &m.session).await else { continue };
        if let Some(t) = snap.temp {
            if t >= alert {
                s.note = format!("chip reached {t:.0}°C");
                return s;
            }
            ts.push(t);
        }
        if snap.vr_temp.is_some_and(|v| v >= 95.0) {
            s.note = "voltage regulator too hot".into();
            return s;
        }
        if let Some(h) = snap.hashrate {
            hs.push(h);
        }
        // a linked smart plug gives the true wall draw
        if let Some(p) = e.live_of(m.id).wall.or(snap.power) {
            ps.push(p);
        }
        exp = exp.max(snap.expected.unwrap_or(0.0));
    }
    let avg = |v: &Vec<f64>| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
    s.hashrate = avg(&hs);
    s.power = avg(&ps);
    s.temp = ts.iter().cloned().fold(None, |a: Option<f64>, b| Some(a.map_or(b, |x| x.max(b))));
    if let (Some(h), Some(p)) = (s.hashrate, s.power) {
        if h > 0.0 {
            s.efficiency = Some(p / (h / 1000.0));
        }
    }
    // stable: enough readings, and hashrate within 8% of what the chips should do
    let enough = hs.len() as u64 >= rounds.saturating_sub(2).max(1);
    s.stable = enough && match (s.hashrate, exp) {
        (Some(h), x) if x > 0.0 => h >= x * 0.92,
        (Some(h), _) => h > 0.0,
        _ => false,
    };
    if !s.stable && s.note.is_empty() {
        s.note = if enough { "hashrate under 92% of expected".into() } else { "too few readings".into() };
    }
    s
}

pub async fn start(e: &Arc<Engine>, m: &MinerRow, quick: bool) -> Result<()> {
    if e.tuner.read().unwrap().as_ref().is_some_and(|r| r.running) {
        bail!("the tuner is already running");
    }
    if !e.live_of(m.id).online {
        bail!("the miner is offline");
    }
    let base = e.client.tuning(&m.ip, &m.kind, &m.session).await?;
    let freq = base.freq.ok_or_else(|| anyhow!("the miner didn't report its clock"))?;
    let mv = base.core_mv.ok_or_else(|| anyhow!("the miner didn't report its core voltage"))?;
    let lim = base.limits.clone().unwrap_or_default();
    let pairs = grid(freq, mv, lim.min_mv.unwrap_or(mv - 60.0).max(900.0), lim.max_freq.unwrap_or(freq), quick);
    if pairs.len() < 2 {
        bail!("there's no room to try anything below the current setting");
    }
    let steps: Vec<Step> = pairs
        .iter()
        .map(|(f, v)| Step { freq: *f, mv: *v, hashrate: None, power: None, efficiency: None, temp: None, stable: false, note: "waiting".into() })
        .collect();
    *e.tuner.write().unwrap() = Some(Run {
        miner_id: m.id,
        name: name(m),
        running: true,
        step: 0,
        steps,
        status: "starting".into(),
        started: db::now(),
        finished: 0,
        base_freq: freq,
        base_mv: mv,
        best: None,
        stop: false,
    });
    let _ = e.db.add_event(Some(m.id), "config", &format!("Efficiency tuner started on {} ({} settings to try)", name(m), pairs.len()));
    let (e, m) = (e.clone(), m.clone());
    let settle = if m.kind == AXEOS { 150 } else { 120 };
    let secs = if quick { 180 } else { 300 };
    tokio::spawn(async move {
        let alert: f64 = e.setting("alert_temp").parse::<f64>().unwrap_or(70.0).max(55.0);
        for (i, (f, v)) in pairs.iter().enumerate() {
            if stopped(&e) {
                break;
            }
            update(&e, |r| {
                r.step = i;
                r.status = format!("trying {f:.0} MHz at {v:.0} mV");
                r.steps[i].note = "measuring".into();
            });
            let t = Tuning { auto_tune: base.auto_tune.map(|_| false), freq: Some(*f), core_mv: Some(*v), ..Default::default() };
            let mut s = match set(&e, &m, &t).await {
                Ok(()) => measure(&e, &m, settle, secs, alert).await,
                Err(x) => Step { freq: *f, mv: *v, hashrate: None, power: None, efficiency: None, temp: None, stable: false, note: x.to_string() },
            };
            s.freq = *f;
            s.mv = *v;
            update(&e, |r| r.steps[i] = s);
        }
        // put the miner's own setting back
        update(&e, |r| r.status = "putting the original setting back".into());
        let back = Tuning { auto_tune: base.auto_tune, freq: Some(freq), core_mv: Some(mv), ..Default::default() };
        let restored = set(&e, &m, &back).await;
        update(&e, |r| {
            r.running = false;
            r.finished = db::now();
            r.best = r
                .steps
                .iter()
                .enumerate()
                .filter(|(_, s)| s.stable && s.efficiency.is_some())
                .min_by(|a, b| a.1.efficiency.partial_cmp(&b.1.efficiency).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(i, _)| i);
            r.status = match (&restored, r.stop) {
                (Err(x), _) => format!("finished, but the original setting couldn't be put back: {x}"),
                (Ok(()), true) => "stopped; original setting back".into(),
                (Ok(()), false) => "finished; original setting back".into(),
            };
        });
        let summary = e.tuner.read().unwrap().as_ref().and_then(|r| r.best.map(|b| (r.steps[b].clone(), r.steps[0].efficiency)));
        let msg = match summary {
            Some((b, first)) => format!(
                "Efficiency tuner on {}: best was {:.0} MHz at {:.0} mV, {:.1} J/TH{}",
                name(&m),
                b.freq,
                b.mv,
                b.efficiency.unwrap_or(0.0),
                first.map(|x| format!(" (now {x:.1})")).unwrap_or_default()
            ),
            None => format!("Efficiency tuner on {} finished without a stable result", name(&m)),
        };
        let _ = e.db.add_event(Some(m.id), "config", &msg);
    });
    Ok(())
}

pub fn stop(e: &Engine) {
    update(e, |r| r.stop = true);
}

/// Writes one of the tried settings to the miner for good (AxeForge's
/// auto-tune stays off, or it would move away from it again).
pub async fn apply(e: &Engine, idx: usize) -> Result<String> {
    let (id, s) = {
        let g = e.tuner.read().unwrap();
        let r = g.as_ref().ok_or_else(|| anyhow!("no tuner results"))?;
        if r.running {
            bail!("wait for the tuner to finish");
        }
        (r.miner_id, r.steps.get(idx).cloned().ok_or_else(|| anyhow!("no such step"))?)
    };
    if !s.stable {
        bail!("that setting wasn't stable");
    }
    let m = e.db.miner(id)?.ok_or_else(|| anyhow!("the miner is gone"))?;
    let cur = e.client.tuning(&m.ip, &m.kind, &m.session).await?;
    set(e, &m, &Tuning { auto_tune: cur.auto_tune.map(|_| false), freq: Some(s.freq), core_mv: Some(s.mv), ..Default::default() }).await?;
    let _ = e.db.add_event(Some(id), "config", &format!("{} set to {:.0} MHz at {:.0} mV from the efficiency tuner", name(&m), s.freq, s.mv));
    Ok(format!("Set to {:.0} MHz at {:.0} mV", s.freq, s.mv))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grids() {
        let g = grid(600.0, 1150.0, 1100.0, 700.0, false);
        assert_eq!(g.len(), 9);
        assert!(g.contains(&(600.0, 1150.0)));
        assert!(g.contains(&(510.0, 1110.0)));
        // the voltage floor cuts the lowest row
        assert_eq!(grid(600.0, 1150.0, 1120.0, 700.0, false).len(), 6);
        assert_eq!(grid(600.0, 1150.0, 1000.0, 700.0, true).len(), 4);
        // never above the board's clock limit
        assert!(grid(700.0, 1200.0, 1000.0, 650.0, false).iter().all(|(f, _)| *f <= 650.0));
    }
}
