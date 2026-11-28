//! Desktop: the shared leaderboard, luck stats and the earnings table.

use eframe::egui::{self, RichText};
use serde_json::Value;

use crate::app::{App, Tone};
use crate::fmt;
use crate::jobs::{self, Job};
use crate::widgets::{self as w, bold};

pub struct WorldState {
    pub board: &'static str,
    pub data: Option<(f64, &'static str, Result<Value, String>)>,
    pub job: Option<Job<(&'static str, Result<Value, String>)>>,
    pub act: Option<Job<Result<String, String>>>,
    pub name: String,
    pub country: String,
}

impl Default for WorldState {
    fn default() -> Self {
        Self { board: "verified", data: None, job: None, act: None, name: String::new(), country: String::new() }
    }
}

fn duration(s: Option<f64>) -> String {
    match s {
        Some(s) if s.is_finite() && s > 0.0 => {
            if s < 3600.0 {
                format!("{:.0} min", (s / 60.0).max(1.0))
            } else if s < 172_800.0 {
                format!("{:.1} h", s / 3600.0)
            } else if s < 63_072_000.0 {
                format!("{:.0} days", s / 86_400.0)
            } else {
                format!("{:.0} years", s / 86_400.0 / 365.0)
            }
        }
        _ => "–".into(),
    }
}

fn flag(cc: &str) -> String {
    if cc.len() == 2 && cc.chars().all(|c| c.is_ascii_uppercase()) {
        cc.chars().filter_map(|c| char::from_u32(0x1F1A5 + c as u32)).collect()
    } else {
        String::new()
    }
}

pub fn world(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64) {
    let p = app.pal;
    if let Some((b, r)) = jobs::poll(&mut app.st.world.job) {
        app.st.world.data = Some((now, b, r));
    }
    if let Some(r) = jobs::poll(&mut app.st.world.act) {
        match r {
            Ok(m) => app.toast(m, Tone::Ok),
            Err(e) => app.toast(e, Tone::Err),
        }
        app.st.world.data = None;
    }
    let board = app.st.world.board;
    let stale = app.st.world.data.as_ref().is_none_or(|(t, b, _)| *b != board || now - t > 120.0);
    if stale && app.st.world.job.is_none() {
        let e = app.engine.clone();
        app.st.world.job = Some(app.spawn(ctx, async move { (board, axe_core::leaderboard::top(&e, board).await.map_err(|x| x.to_string())) }));
    }
    let joined = app.setting("lb_enabled") == "1";
    let my_id = app.setting("lb_id");
    let mut join = false;
    let mut leave = false;
    if !joined {
        w::card(ui, &p, |ui| {
            w::h3(ui, &p, "Join the AxeMobile leaderboard");
            ui.label(RichText::new("Every 30 minutes AxeMobile sends your fleet's name, hashrate, number of miners, best share and blocks. Nothing else: no IP addresses, wallets or pools. Shares found on AxePool count as verified, because the server hashes the share itself. Leave any time and your entry is deleted.").size(12.0).color(p.dim));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.st.world.name).hint_text("Name to show (24 characters)").char_limit(24).desired_width(260.0));
                ui.add(egui::TextEdit::singleline(&mut app.st.world.country).hint_text("Country (RO, US…)").char_limit(2).desired_width(120.0));
                if w::primary(ui, &p, if app.st.world.act.is_some() { "Joining…" } else { "Join" }).clicked() && !app.st.world.name.trim().is_empty() {
                    join = true;
                }
            });
        });
        ui.add_space(14.0);
    }
    w::card(ui, &p, |ui| {
        let mut b = app.st.world.board;
        ui.horizontal(|ui| {
            if w::seg(ui, &p, &mut b, &[("verified", "Verified best"), ("week", "This week"), ("best", "Claimed best"), ("hashrate", "Hashrate")], true) {
                app.st.world.board = b;
            }
            if joined {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if w::confirm_button(ui, &p, true, "Leave", "Leave and delete?") {
                        leave = true;
                    }
                });
            }
        });
        ui.label(
            RichText::new(match b {
                "verified" => "Best AxePool shares, each checked by the server from its block header.",
                "week" => "Best verified share since Monday (UTC).",
                "best" => "Best share each fleet reports. Not checked, so take it with a pinch of salt.",
                _ => "Fleets heard from in the last day.",
            })
            .size(12.0)
            .color(p.dim),
        );
        ui.add_space(6.0);
        match &app.st.world.data {
            None => {
                ui.label(RichText::new("Loading…").color(p.dim));
            }
            Some((_, _, Err(e))) => {
                ui.label(RichText::new(format!("Can't reach the leaderboard: {e}")).color(p.bad));
            }
            Some((_, _, Ok(v))) => {
                let entries = v["entries"].as_array().cloned().unwrap_or_default();
                if entries.is_empty() {
                    ui.label(RichText::new("Nobody here yet.").color(p.dim));
                }
                let val = |r: &Value| -> String {
                    match b {
                        "hashrate" => fmt::hash_str(r["hashrate"].as_f64()),
                        "verified" => fmt::diff(r["verified_best"].as_f64().unwrap_or(0.0)),
                        "week" => fmt::diff(r["week_best"].as_f64().unwrap_or(0.0)),
                        _ => fmt::diff(r["best"].as_f64().unwrap_or(0.0)),
                    }
                };
                for r in &entries {
                    let me = r["id"].as_str() == Some(my_id.as_str());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{:>3}", r["rank"].as_i64().unwrap_or(0))).font(bold(14.0)).color(p.warn));
                        ui.label(RichText::new(format!("{} {}", flag(r["country"].as_str().unwrap_or("")), r["name"].as_str().unwrap_or(""))).font(bold(14.0)).color(if me { p.pri } else { p.text }));
                        let n = r["miners"].as_i64().unwrap_or(0);
                        ui.label(RichText::new(format!("{n} miner{}", if n == 1 { "" } else { "s" })).size(12.0).color(p.dim));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(val(r)).font(bold(15.0)));
                        });
                    });
                }
                if let Some(me) = v.get("me").filter(|m| m.is_object()) {
                    if !entries.iter().any(|e| e["id"] == me["id"]) {
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("You're #{} of {} with {}.", me["rank"].as_i64().map(|x| x.to_string()).unwrap_or_else(|| "–".into()), v["total"].as_i64().unwrap_or(0), val(me))).color(p.dim));
                    }
                }
            }
        }
    });
    if join {
        let (e, name, cc) = (app.engine.clone(), app.st.world.name.trim().to_string(), app.st.world.country.trim().to_uppercase());
        app.st.world.act = Some(app.spawn(ctx, async move {
            e.db.set_setting("lb_name", &name).map_err(|x| x.to_string())?;
            e.db.set_setting("lb_country", &cc).map_err(|x| x.to_string())?;
            axe_core::leaderboard::join(&e).await.map(|_| "You're on the leaderboard".to_string()).map_err(|x| x.to_string())
        }));
    }
    if leave {
        let e = app.engine.clone();
        app.st.world.act = Some(app.spawn(ctx, async move { axe_core::leaderboard::leave(&e).await.map(|_| "Left; your entry is deleted".to_string()).map_err(|x| x.to_string()) }));
    }
}

pub fn luck(app: &mut App, ui: &mut egui::Ui) {
    let p = app.pal;
    let v = match axe_core::stats::luck(&app.engine, 30) {
        Ok(v) => v,
        Err(e) => {
            ui.label(RichText::new(e.to_string()).color(p.bad));
            return;
        }
    };
    w::cols(ui, 2, 14.0, |i, ui| {
        w::card(ui, &p, |ui| {
            ui.set_min_height(200.0);
            if i == 0 {
                w::h3(ui, &p, "How long until");
                ui.label(RichText::new(format!("Average wait at the fleet's {}. Any share can be the lucky one.", fmt::hash_str(v["hashrate"].as_f64()))).size(12.0).color(p.dim));
                let mut rows: Vec<(String, String)> = v["eta"].as_array().into_iter().flatten().map(|x| (format!("a {} share", fmt::diff(x["diff"].as_f64().unwrap_or(0.0))), duration(x["secs"].as_f64()))).collect();
                rows.push(("a block (solo)".into(), duration(v["block_eta_secs"].as_f64())));
                let r: Vec<(&str, String)> = rows.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
                w::kv(ui, &p, "eta", &r);
            } else {
                w::h3(ui, &p, "Best share today and this week");
                for m in v["miners"].as_array().into_iter().flatten() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(m["name"].as_str().unwrap_or("")).font(bold(13.5)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(format!("ever {}", fmt::diff(m["ever"].as_f64().unwrap_or(0.0))));
                            ui.label(RichText::new(format!("7 days {}", fmt::diff(m["week"].as_f64().unwrap_or(0.0)))).color(p.dim));
                            let t = m["today"].as_f64().unwrap_or(0.0);
                            let lucky = t > m["expected_today"].as_f64().unwrap_or(f64::MAX);
                            ui.label(RichText::new(format!("today {}", fmt::diff(t))).color(if lucky { p.good } else { p.text }));
                        });
                    });
                }
            }
        });
    });
    ui.add_space(14.0);
    w::card(ui, &p, |ui| {
        w::h3(ui, &p, "Luck by day");
        ui.label(RichText::new("The fleet's best share each day against the typical best for its hashrate. Above 100% is a lucky day.").size(12.0).color(p.dim));
        ui.add_space(4.0);
        egui::Grid::new("luck").num_columns(4).spacing([30.0, 6.0]).show(ui, |ui| {
            for h in ["DAY", "BEST", "TYPICAL", "LUCK"] {
                ui.label(RichText::new(h).font(bold(10.5)).color(p.dim));
            }
            ui.end_row();
            for d in v["days"].as_array().into_iter().flatten().rev() {
                ui.label(d["date"].as_str().unwrap_or(""));
                ui.label(d["best"].as_f64().map(fmt::diff).unwrap_or_else(|| "–".into()));
                ui.label(RichText::new(fmt::diff(d["expected"].as_f64().unwrap_or(0.0))).color(p.dim));
                match d["luck"].as_f64() {
                    Some(l) => ui.label(RichText::new(format!("{:.0}%", l * 100.0)).color(if l >= 1.0 { p.good } else { p.warn })),
                    None => ui.label("–"),
                };
                ui.end_row();
            }
        });
    });
    let hist = v["histogram"].as_array().cloned().unwrap_or_default();
    if !hist.is_empty() {
        ui.add_space(14.0);
        w::card(ui, &p, |ui| {
            w::h3(ui, &p, "AxePool shares by difficulty");
            ui.label(RichText::new("Every share your miners sent to AxePool, grouped by size. Each step to the right is ten times rarer.").size(12.0).color(p.dim));
            let max = hist.iter().filter_map(|h| h["n"].as_f64()).fold(1.0, f64::max);
            for h in &hist {
                let n = h["n"].as_f64().unwrap_or(0.0);
                ui.horizontal(|ui| {
                    ui.allocate_ui(egui::vec2(70.0, 18.0), |ui| {
                        ui.label(format!("{}+", fmt::diff(10f64.powi(h["exp"].as_i64().unwrap_or(0) as i32))));
                    });
                    w::bar(ui, &p, ((n + 1.0).log10() / (max + 1.0).log10()) as f32, None);
                });
                ui.label(RichText::new(format!("{n:.0} shares")).size(11.0).color(p.dim));
            }
        });
    }
}

pub fn earnings(app: &mut App, ui: &mut egui::Ui, days: i64) {
    let p = app.pal;
    let Ok(v) = axe_core::stats::earnings(&app.engine, days) else { return };
    let sym = v["symbol"].as_str().unwrap_or("€").to_string();
    let pc = v["power_currency"].as_str().unwrap_or("").to_string();
    let mut fiat = if v["fiat"].as_str() == Some("usd") { "usd" } else { "eur" };
    let mut export = false;
    w::card(ui, &p, |ui| {
        w::h3_row(ui, &p, "Earnings and power", |ui| {
            if w::small(ui, &p, "CSV for taxes (365 days)").clicked() {
                export = true;
            }
            if w::seg(ui, &p, &mut fiat, &[("eur", "EUR"), ("usd", "USD")], true) {
                app.set_setting("earn_fiat", fiat);
            }
        });
        ui.label(RichText::new(format!("What your fleet's hashrate would have earned on a pay-per-share pool each day (block subsidy only, no fees), at that day's difficulty and Bitcoin price, next to the power it used. It's a yardstick, not what any pool paid you.{}", if pc != sym { format!(" Power cost is in {pc}, so it isn't subtracted.") } else { String::new() })).size(12.0).color(p.dim));
        ui.add_space(6.0);
        let t = &v["total"];
        ui.horizontal(|ui| {
            w::big(ui, &p, &format!("{:.0}", t["sats"].as_f64().unwrap_or(0.0)), "sats", Some(p.warn));
            ui.add_space(20.0);
            w::big(ui, &p, &format!("{sym}{:.2}", t["value"].as_f64().unwrap_or(0.0)), "worth", None);
            ui.add_space(20.0);
            w::big(ui, &p, &format!("{pc}{:.2}", t["cost"].as_f64().unwrap_or(0.0)), "power", None);
        });
        ui.add_space(6.0);
        egui::Grid::new("earn").num_columns(6).spacing([26.0, 6.0]).show(ui, |ui| {
            for h in ["DAY", "HASHRATE", "SATS", "WORTH", "POWER", "NET"] {
                ui.label(RichText::new(h).font(bold(10.5)).color(p.dim));
            }
            ui.end_row();
            for d in v["days"].as_array().into_iter().flatten().rev() {
                ui.label(d["date"].as_str().unwrap_or(""));
                ui.label(fmt::hash_str(d["hashrate"].as_f64()));
                ui.label(format!("{:.0}", d["sats"].as_f64().unwrap_or(0.0)));
                ui.label(d["value"].as_f64().map(|x| format!("{sym}{x:.2}")).unwrap_or_else(|| "–".into()));
                ui.label(d["cost"].as_f64().map(|x| format!("{pc}{x:.2}")).unwrap_or_else(|| "–".into()));
                match d["net"].as_f64() {
                    Some(n) => ui.label(RichText::new(format!("{sym}{n:.2}")).color(if n < 0.0 { p.bad } else { p.good })),
                    None => ui.label("–"),
                };
                ui.end_row();
            }
        });
        let blocks = v["blocks"].as_array().cloned().unwrap_or_default();
        if !blocks.is_empty() {
            ui.add_space(10.0);
            w::h3(ui, &p, "Solo blocks");
            for b in blocks {
                ui.label(format!(
                    "{} · {} · {:.8} BTC · {}",
                    b["date"].as_str().unwrap_or(""),
                    b["who"].as_str().unwrap_or(""),
                    b["sats"].as_f64().unwrap_or(0.0) / 1e8,
                    b["value"].as_f64().map(|x| format!("{sym}{x:.2}")).unwrap_or_else(|| "–".into())
                ));
            }
        }
    });
    if export {
        match axe_core::stats::earnings_csv(&app.engine, 365) {
            Ok(csv) => {
                if let Some(path) = rfd::FileDialog::new().set_directory(crate::sys::exports_dir()).set_file_name("axemobile-earnings.csv").add_filter("CSV", &["csv"]).save_file() {
                    match std::fs::write(&path, csv) {
                        Ok(()) => app.toast(format!("Saved {}", path.display()), Tone::Ok),
                        Err(e) => app.toast(format!("Couldn't save: {e}"), Tone::Err),
                    }
                }
            }
            Err(e) => app.toast(e.to_string(), Tone::Err),
        }
    }
}
