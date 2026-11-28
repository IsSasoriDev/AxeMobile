//! Desktop cards for the efficiency tuner and firmware update progress.

use eframe::egui::{self, RichText};

use crate::app::{App, Tone};
use crate::fmt;
use crate::widgets::{self as w, bold};

/// The efficiency tuner for one miner (Tuning page).
pub fn card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, miner_id: i64, online: bool) {
    let p = app.pal;
    let run = app.engine.tuner.read().unwrap().clone();
    let mine = run.as_ref().filter(|r| r.miner_id == miner_id).cloned();
    let other = run.as_ref().filter(|r| r.running && r.miner_id != miner_id).map(|r| r.name.clone());
    let mut start: Option<bool> = None;
    let mut stop = false;
    let mut apply: Option<usize> = None;
    if mine.as_ref().is_some_and(|r| r.running) {
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
    }
    w::card(ui, &p, |ui| {
        w::h3_row(ui, &p, "Efficiency tuner", |ui| {
            if mine.as_ref().is_some_and(|r| r.running) {
                if w::small(ui, &p, "Stop").clicked() {
                    stop = true;
                }
            } else if online && other.is_none() {
                if w::confirm_button(ui, &p, true, "Full", "Start? (about 70 min)") {
                    start = Some(false);
                }
                if w::confirm_button(ui, &p, true, "Quick", "Start? (about 25 min)") {
                    start = Some(true);
                }
            }
        });
        ui.label(
            RichText::new("Tries a few clock and core voltage pairs at and below the current one, measures each for a few minutes, and shows which gives the best J/TH while hashing at least 92% of expected. Steps that get too hot stop early. The miner's own setting goes back at the end; nothing changes for good until you pick a result.")
                .size(12.0)
                .color(p.dim),
        );
        if let Some(n) = &other {
            ui.label(RichText::new(format!("The tuner is busy with {n}.")).color(p.dim));
        }
        let Some(r) = &mine else { return };
        ui.add_space(6.0);
        ui.label(RichText::new(&r.status).color(p.warn));
        ui.add_space(4.0);
        let base = r.steps.first().and_then(|s| s.efficiency);
        egui::Grid::new("tuner").num_columns(7).spacing([22.0, 8.0]).show(ui, |ui| {
            for h in ["CLOCK", "CORE", "HASHRATE", "POWER", "J/TH", "TEMP", ""] {
                ui.label(RichText::new(h).font(bold(10.5)).color(p.dim));
            }
            ui.end_row();
            for (i, s) in r.steps.iter().enumerate() {
                let best = r.best == Some(i);
                ui.label(format!("{:.0} MHz{}", s.freq, if i == 0 { " (now)" } else { "" }));
                ui.label(format!("{:.0} mV", s.mv));
                ui.label(s.hashrate.map(|h| fmt::hash_str(Some(h))).unwrap_or_else(|| "–".into()));
                ui.label(s.power.map(|x| format!("{x:.1} W")).unwrap_or_else(|| "–".into()));
                let eff = s.efficiency.map(|x| format!("{x:.1}")).unwrap_or_else(|| "–".into());
                let better = match (best, base, s.efficiency) {
                    (true, Some(b), Some(x)) if i > 0 => format!("  ({:.0}% better)", (b - x) / b * 100.0),
                    _ => String::new(),
                };
                ui.label(RichText::new(format!("{eff}{better}")).color(if best { p.good } else { p.text }));
                ui.label(s.temp.map(|t| format!("{t:.0}°")).unwrap_or_else(|| "–".into()));
                if r.running && i == r.step {
                    w::pill(ui, "testing", p.warn, true);
                } else if s.stable {
                    if !r.running && i > 0 {
                        if w::confirm_button(ui, &p, true, "Use this", "Use it?") {
                            apply = Some(i);
                        }
                    } else {
                        ui.label(RichText::new("stable").color(p.good));
                    }
                } else {
                    ui.label(RichText::new(if s.note.is_empty() { "unstable" } else { &s.note }).size(12.0).color(if s.note == "waiting" { p.dim } else { p.bad }));
                }
                ui.end_row();
            }
        });
    });
    ui.add_space(14.0);
    let e = app.engine.clone();
    if let Some(quick) = start {
        let Some(m) = app.miner(miner_id).map(|m| m.row.clone()) else { return };
        app.st.tuner_job = Some(app.spawn(ctx, async move { axe_core::tuner::start(&e, &m, quick).await.map(|_| "Tuner started".to_string()).map_err(|x| x.to_string()) }));
    } else if stop {
        axe_core::tuner::stop(&app.engine);
    } else if let Some(i) = apply {
        app.st.tuner_job = Some(app.spawn(ctx, async move { axe_core::tuner::apply(&e, i).await.map_err(|x| x.to_string()) }));
    }
    if let Some(r) = crate::jobs::poll(&mut app.st.tuner_job) {
        match r {
            Ok(m) => app.toast(m, Tone::Ok),
            Err(x) => app.toast(x, Tone::Err),
        }
    }
}

/// Firmware updates running or finished in the last hour.
pub fn firmware_progress(app: &mut App, ui: &mut egui::Ui, only: Option<i64>) {
    let p = app.pal;
    let now = axe_core::db::now();
    let mut rows: Vec<(i64, axe_core::ota::Progress)> = app
        .engine
        .ota
        .read()
        .unwrap()
        .iter()
        .filter(|(id, x)| only.is_none_or(|o| o == **id) && (x.running || now - x.finished < 3600))
        .map(|(id, x)| (*id, x.clone()))
        .collect();
    if rows.is_empty() {
        return;
    }
    rows.sort_by_key(|r| -r.1.started);
    if rows.iter().any(|r| r.1.running) {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
    }
    w::card(ui, &p, |ui| {
        w::h3(ui, &p, "Firmware updates");
        ui.add_space(4.0);
        for (id, x) in &rows {
            let name = app.miner(*id).map(|m| m.name()).unwrap_or_else(|| id.to_string());
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).font(bold(13.5)));
                if !x.from.is_empty() {
                    ui.label(RichText::new(format!("{} → {}", x.from, x.to)).size(12.0).color(p.dim));
                }
                let (txt, col) = if !x.error.is_empty() { (format!("{}: {}", x.step, x.error), p.bad) } else if x.running { (x.step.clone(), p.warn) } else { (x.step.clone(), p.good) };
                ui.label(RichText::new(txt).color(col));
            });
        }
        ui.label(RichText::new("Miners update one at a time. Each has to come back mining on the new version before the next starts; if one fails, the rest are left alone.").size(12.0).color(p.dim));
    });
    ui.add_space(14.0);
}

/// Starts updating the given miners; toasts the outcome of starting.
pub fn start_update(app: &mut App, ctx: &egui::Context, ids: Vec<i64>) {
    let e = app.engine.clone();
    app.st.tuner_job = Some(app.spawn(ctx, async move { axe_core::ota::start_many(&e, ids).await.map(|_| "Updating, one miner at a time".to_string()).map_err(|x| x.to_string()) }));
}
