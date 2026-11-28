//! Automation: auto-recovery, power schedules, the price rule and phone alerts.

use std::collections::HashMap;

use axe_core::automation::{Mode, Window};
use eframe::egui::{self, RichText};

use crate::app::{App, Tone};
use crate::jobs::{self, Job};
use crate::widgets::{self as w, bold, ic};

use super::header;

const KEYS: &[&str] = &[
    "ar_enabled", "ar_low_min", "ar_nopool_min", "ar_max_day", "ar_backup_pool", "eco_pct", "low_pct", "price_source", "price_area", "price_token",
    "price_max", "price_mode", "price_group", "alert_telegram_token", "alert_telegram_chat", "alert_discord", "alert_ntfy", "alert_kinds",
    "alert_summary", "alert_summary_hour",
];
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[derive(Default)]
pub struct AutoPage {
    loaded: bool,
    f: HashMap<String, String>,
    windows: Vec<Window>,
    test: Option<Job<Result<(), String>>>,
}

impl AutoPage {
    fn load(&mut self, app: &App) {
        self.f = KEYS.iter().map(|k| (k.to_string(), app.engine.setting(k))).collect();
        self.windows = axe_core::automation::windows(&app.engine);
        self.loaded = true;
    }
    fn get(&mut self, k: &str) -> &mut String {
        self.f.entry(k.to_string()).or_default()
    }
}

fn field(ui: &mut egui::Ui, p: &crate::theme::Pal, label: &str, v: &mut String, secret: bool) {
    ui.add_space(4.0);
    ui.label(RichText::new(label).size(12.0).color(p.dim));
    ui.add(egui::TextEdit::singleline(v).password(secret).desired_width(f32::INFINITY));
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Full => "Full power",
        Mode::Eco => "Eco",
        Mode::Low => "Low power",
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let p = app.pal;
    if !app.st.automation.loaded {
        let mut s = std::mem::take(&mut app.st.automation);
        s.load(app);
        app.st.automation = s;
    }
    if let Some(r) = jobs::poll(&mut app.st.automation.test) {
        match r {
            Ok(()) => app.toast("Test sent", Tone::Ok),
            Err(e) => app.toast(e, Tone::Err),
        }
    }
    header(ui, app, "Automation", |ui| {
        ui.label(RichText::new("Runs inside AxeMobile, once a minute, while it's open.").color(p.dim));
    });
    let groups = app.engine.db.groups().unwrap_or_default();
    let mut save: Vec<&'static str> = vec![];
    let mut save_windows = false;
    let mut test = false;

    // ---- recovery
    w::card(ui, &p, |ui| {
        let st = &mut app.st.automation;
        w::h3(ui, &p, "Auto-recovery");
        let mut on = st.get("ar_enabled") == "1";
        if w::switch_row(
            ui,
            &p,
            "Fix stuck miners by myself",
            "Restarts a miner that hashes under 25% of what it should, or has no pool, for the time below. If a restart doesn't bring the pool back, it moves the miner to the backup pool.",
            &mut on,
        ) {
            *st.get("ar_enabled") = if on { "1" } else { "0" }.into();
            save.push("ar_enabled");
        }
        w::cols(ui, 3, 12.0, |i, ui| match i {
            0 => field(ui, &p, "Low hashrate for (minutes)", st.get("ar_low_min"), false),
            1 => field(ui, &p, "No pool for (minutes)", st.get("ar_nopool_min"), false),
            _ => field(ui, &p, "At most, per miner per day", st.get("ar_max_day"), false),
        });
        field(ui, &p, "Backup pool (host:port, optional)", st.get("ar_backup_pool"), false);
        ui.add_space(8.0);
        if w::primary(ui, &p, &format!("{}  Save", ic::SAVE)).clicked() {
            save.extend(["ar_low_min", "ar_nopool_min", "ar_max_day", "ar_backup_pool"]);
        }
    });
    ui.add_space(14.0);

    // ---- schedule
    w::card(ui, &p, |ui| {
        let st = &mut app.st.automation;
        w::h3_row(ui, &p, "Power schedule", |ui| {
            if w::small(ui, &p, &format!("{}  Add a time", ic::ADD)).clicked() {
                st.windows.push(Window { enabled: true, name: String::new(), days: vec![], from: "22:00".into(), to: "07:00".into(), mode: Mode::Eco, group: String::new() });
            }
        });
        let eco = st.get("eco_pct").clone();
        let low = st.get("low_pct").clone();
        ui.label(
            RichText::new(format!("Eco runs the chips at {eco}% of their clock, low power at {low}%. When a window ends, each miner gets its own settings back."))
                .size(12.0)
                .color(p.dim),
        );
        if st.windows.is_empty() {
            ui.label(RichText::new("No times set. Add one to run quieter at night, for example.").color(p.dim));
        }
        let mut remove = None;
        for (i, win) in st.windows.iter_mut().enumerate() {
            ui.add_space(8.0);
            egui::Frame::new().fill(p.panel2).corner_radius(10).inner_margin(10).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Name").size(12.0).color(p.dim));
                    ui.add(egui::TextEdit::singleline(&mut win.name).hint_text("Night").desired_width(140.0));
                    ui.label(RichText::new("From").size(12.0).color(p.dim));
                    ui.add(egui::TextEdit::singleline(&mut win.from).desired_width(56.0));
                    ui.label(RichText::new("to").size(12.0).color(p.dim));
                    ui.add(egui::TextEdit::singleline(&mut win.to).desired_width(56.0));
                    w::seg(ui, &p, &mut win.mode, &[(Mode::Eco, "Eco"), (Mode::Low, "Low power")], true);
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (j, d) in DAYS.iter().enumerate() {
                        let on = win.days.is_empty() || win.days.contains(&(j as u8));
                        if w::button(ui, &p, if on { w::Kind::Primary } else { w::Kind::Alt }, true, d).clicked() {
                            let mut all: Vec<u8> = if win.days.is_empty() { (0..7).collect() } else { win.days.clone() };
                            if on { all.retain(|x| *x != j as u8) } else { all.push(j as u8) }
                            all.sort();
                            win.days = if all.len() == 7 { vec![] } else { all };
                        }
                    }
                    ui.add_space(8.0);
                    egui::ComboBox::from_id_salt(("win-group", i))
                        .selected_text(if win.group.is_empty() { "All miners".to_string() } else { win.group.clone() })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut win.group, String::new(), "All miners");
                            for g in &groups {
                                ui.selectable_value(&mut win.group, g.clone(), g);
                            }
                        });
                    w::check(ui, &p, &mut win.enabled);
                    ui.label(RichText::new("On").size(12.0));
                    if w::small(ui, &p, "Remove").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            st.windows.remove(i);
            save_windows = true;
        }
        ui.add_space(8.0);
        w::cols(ui, 3, 12.0, |i, ui| match i {
            0 => field(ui, &p, "Eco clock (% of normal)", st.get("eco_pct"), false),
            1 => field(ui, &p, "Low power clock (%)", st.get("low_pct"), false),
            _ => {}
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if w::primary(ui, &p, &format!("{}  Save schedule", ic::SAVE)).clicked() {
                save_windows = true;
                save.extend(["eco_pct", "low_pct"]);
            }
            ui.label(RichText::new("AxeOS miners restart to change clock. AxeForge's auto-tune is paused during a window.").size(12.0).color(p.dim));
        });
    });
    ui.add_space(14.0);

    // ---- price
    let price = app.engine.price.read().unwrap().clone();
    w::card(ui, &p, |ui| {
        let st = &mut app.st.automation;
        w::h3_row(ui, &p, "Electricity price", |ui| {
            if let Some(pr) = &price {
                ui.label(RichText::new(format!("now {}{:.3}/kWh · {}", pr.currency, pr.value, pr.source)).size(12.0).color(p.dim));
            }
        });
        ui.label(
            RichText::new("Slows the miners down while power costs more than your limit. Nord Pool and aWATTar prices are wholesale, without taxes or grid fees; Tibber's are what you pay.")
                .size(12.0)
                .color(p.dim),
        );
        ui.add_space(6.0);
        let mut src: &'static str = match st.get("price_source").as_str() {
            "nordpool" => "nordpool",
            "awattar" => "awattar",
            "tibber" => "tibber",
            _ => "off",
        };
        w::seg(ui, &p, &mut src, &[("off", "Off"), ("nordpool", "Nord Pool"), ("awattar", "aWATTar"), ("tibber", "Tibber")], false);
        *st.get("price_source") = src.to_string();
        w::cols(ui, 2, 12.0, |i, ui| match i {
            0 => {
                if src == "tibber" {
                    field(ui, &p, "Tibber API token", st.get("price_token"), true)
                } else if src == "awattar" {
                    field(ui, &p, "Country (de or at)", st.get("price_area"), false)
                } else {
                    field(ui, &p, "Area (SE3, NO1, FI, DK1…)", st.get("price_area"), false)
                }
            }
            _ => field(ui, &p, "Slow down above (per kWh)", st.get("price_max"), false),
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let mut m = if st.get("price_mode") == "low" { Mode::Low } else { Mode::Eco };
            if w::seg(ui, &p, &mut m, &[(Mode::Eco, "Eco"), (Mode::Low, "Low power")], true) {
                *st.get("price_mode") = if m == Mode::Low { "low" } else { "eco" }.into();
            }
            let g = st.get("price_group").clone();
            egui::ComboBox::from_id_salt("price-group").selected_text(if g.is_empty() { "All miners".to_string() } else { g }).show_ui(ui, |ui| {
                let v = st.get("price_group");
                ui.selectable_value(v, String::new(), "All miners");
                for gr in &groups {
                    ui.selectable_value(v, gr.clone(), gr);
                }
            });
            if w::primary(ui, &p, &format!("{}  Save", ic::SAVE)).clicked() {
                save.extend(["price_source", "price_area", "price_token", "price_max", "price_mode", "price_group"]);
            }
        });
    });
    ui.add_space(14.0);

    // ---- right now
    let status = axe_core::automation::status(&app.engine);
    if let Some(list) = status["miners"].as_array().filter(|l| !l.is_empty()) {
        w::card(ui, &p, |ui| {
            w::h3(ui, &p, "Right now");
            ui.add_space(4.0);
            for m in list {
                let mode: Mode = serde_json::from_value(m["mode"].clone()).unwrap_or_default();
                let want: Mode = serde_json::from_value(m["wanted"].clone()).unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(m["name"].as_str().unwrap_or("")).font(bold(13.5)));
                    let txt = if want != mode { format!("{} → {}", mode_name(mode), mode_name(want)) } else { mode_name(mode).to_string() };
                    ui.label(RichText::new(txt).color(if mode == Mode::Full { p.good } else { p.warn }));
                    let why = m["why"].as_str().unwrap_or("");
                    if !why.is_empty() {
                        ui.label(RichText::new(why).size(12.0).color(p.dim));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{} recovery restart(s) today", m["recovery_restarts_24h"].as_u64().unwrap_or(0))).size(12.0).color(p.dim));
                    });
                });
            }
        });
        ui.add_space(14.0);
    }

    // ---- alerts
    w::card(ui, &p, |ui| {
        let st = &mut app.st.automation;
        w::h3(ui, &p, "Phone alerts");
        ui.label(RichText::new("Sends the activity feed to your phone. Fill in one or more. Several events at once arrive as one message.").size(12.0).color(p.dim));
        w::cols(ui, 2, 12.0, |i, ui| match i {
            0 => field(ui, &p, "Telegram bot token (from @BotFather)", st.get("alert_telegram_token"), true),
            _ => field(ui, &p, "Telegram chat ID (from @userinfobot)", st.get("alert_telegram_chat"), false),
        });
        w::cols(ui, 2, 12.0, |i, ui| match i {
            0 => field(ui, &p, "Discord webhook URL", st.get("alert_discord"), true),
            _ => field(ui, &p, "ntfy topic or URL", st.get("alert_ntfy"), true),
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if w::primary(ui, &p, &format!("{}  Save", ic::SAVE)).clicked() {
                save.extend(["alert_telegram_token", "alert_telegram_chat", "alert_discord", "alert_ntfy"]);
                test = false;
            }
            if w::alt(ui, &p, if st.test.is_some() { "Sending…" } else { "Send a test" }).clicked() && st.test.is_none() {
                save.extend(["alert_telegram_token", "alert_telegram_chat", "alert_discord", "alert_ntfy"]);
                test = true;
            }
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Send these").size(12.0).color(p.dim));
        let mut kinds: Vec<String> = st.get("alert_kinds").split(',').filter(|s| !s.is_empty()).map(String::from).collect();
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (k, label) in axe_core::alerts::KINDS {
                let on = kinds.iter().any(|x| x == k);
                if w::button(ui, &p, if on { w::Kind::Primary } else { w::Kind::Alt }, true, label).clicked() {
                    if on { kinds.retain(|x| x != k) } else { kinds.push(k.to_string()) }
                    changed = true;
                }
            }
        });
        if changed {
            *st.get("alert_kinds") = kinds.join(",");
            save.push("alert_kinds");
        }
        ui.add_space(8.0);
        let hour = st.get("alert_summary_hour").clone();
        let mut sum = st.get("alert_summary") == "1";
        if w::switch_row(ui, &p, "Daily summary", &format!("Fleet hashrate, energy, uptime and anything that needs a look, every day at {hour}:00."), &mut sum) {
            *st.get("alert_summary") = if sum { "1" } else { "0" }.into();
            save.push("alert_summary");
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Hour").size(12.0).color(p.dim));
            ui.add(egui::TextEdit::singleline(st.get("alert_summary_hour")).desired_width(50.0));
            if w::small(ui, &p, "Save").clicked() {
                save.push("alert_summary_hour");
            }
        });
    });

    // ---- write what changed
    if !save.is_empty() || save_windows {
        let vals: Vec<(&str, String)> = save.iter().map(|k| (*k, app.st.automation.get(k).trim().to_string())).collect();
        for (k, v) in vals {
            app.set_setting(k, &v);
        }
        if save_windows {
            let json = serde_json::to_string(&app.st.automation.windows).unwrap_or_else(|_| "[]".into());
            app.set_setting("schedules", &json);
        }
        if !test {
            app.toast("Saved", Tone::Ok);
        }
    }
    if test {
        let e = app.engine.clone();
        app.st.automation.test = Some(app.spawn(ctx, async move {
            let ch = axe_core::alerts::Channels::from(&e);
            if !ch.any() {
                return Err("Set up Telegram, Discord or ntfy first".into());
            }
            let errs = axe_core::alerts::send(&e, &ch, "✅ AxeMobile test", &axe_core::alerts::summary_text(&e), false).await;
            if errs.is_empty() { Ok(()) } else { Err(errs.join("; ")) }
        }));
    }
}
