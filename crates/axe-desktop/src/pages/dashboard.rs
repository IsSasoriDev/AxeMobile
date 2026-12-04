use eframe::egui::{self, RichText, Sense, Vec2};

use crate::app::{App, Page};
use crate::fmt;
use crate::widgets::{self as w, bold, Series};

use super::{events_list, header, kind_tag, status_pill, RANGES};

pub fn show(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let p = app.pal;
    let f = app.fleet.clone();
    header(ui, app, "Dashboard", |ui| {
        if f.total > 0 {
            let col = if f.online == f.total { p.good } else if f.online > 0 { p.warn } else { p.bad };
            w::pill(ui, &format!("{}/{} online", f.online, f.total), col, true);
        }
    });

    if f.total == 0 {
        w::card(ui, &p, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(RichText::new("No miners yet").font(bold(20.0)));
                ui.label(RichText::new("Add a miner by IP or scan your network. AxeForge and AxeOS (Bitaxe, NerdAxe, NerdQaxe) are supported.").color(p.dim));
                ui.add_space(12.0);
                if w::primary(ui, &p, &format!("{}  Add miners", w::ic::ADD)).clicked() {
                    app.page = Page::Swarm;
                }
                ui.add_space(40.0);
            });
        });
        return;
    }

    // hero: gauge + fleet chart, kept the same height
    let range = app.st.dash_range;
    let hist = app.history(now, None, range);
    let avail = ui.available_width();
    let hero_id = egui::Id::unique("dash-hero-h");
    let hero_h: f32 = ui.ctx().data(|d| d.get_temp(hero_id)).unwrap_or(0.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        ui.allocate_ui_with_layout(Vec2::new(250.0, 0.0), egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.set_width(250.0);
            w::card(ui, &p, |ui| {
                ui.set_min_height((hero_h - 32.0).max(0.0));
                ui.vertical_centered(|ui| {
                    let pad = ((hero_h - 32.0 - 210.0) / 2.0).max(0.0);
                    ui.add_space(pad);
                    let sub = if f.expected > 0.0 { format!("{:.1}% of expected", f.hashrate / f.expected * 100.0) } else { "total hashrate".into() };
                    w::gauge(ui, &p, Some(f.hashrate), f.expected.max(f.hashrate).max(1.0), &sub);
                });
            });
        });
        let cw = avail - 250.0 - 14.0;
        ui.allocate_ui_with_layout(Vec2::new(cw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(cw);
            let r = w::card_ex(ui, &p, true, |ui| {
                let mut r = app.st.dash_range;
                let mut se = app.st.dash_series;
                let title = match se {
                    Series::Hashrate => "Fleet hashrate",
                    Series::Temp => "Average chip temperature",
                    Series::Power => "Fleet power",
                };
                w::h3_row(ui, &p, title, |ui| {
                    w::seg(ui, &p, &mut r, &RANGES, true);
                    w::seg(ui, &p, &mut se, &[(Series::Hashrate, "Hashrate"), (Series::Temp, "Temp"), (Series::Power, "Power")], true);
                });
                app.st.dash_range = r;
                app.st.dash_series = se;
                ui.add_space(4.0);
                w::chart(ui, &p, &hist, se, (se == Series::Hashrate).then_some(Series::Temp), 186.0);
            });
            ui.ctx().data_mut(|d| d.insert_temp(hero_id, r.response.rect.height()));
        });
    });
    ui.add_space(14.0);

    let rej = if f.accepted + f.rejected > 0.0 { f.rejected / (f.accepted + f.rejected) * 100.0 } else { 0.0 };
    let (hv, hu) = fmt::hash(Some(f.hashrate));
    let power_sub = format!(
        "{}{}",
        f.efficiency.map(|e| format!("{e:.1} J/TH")).unwrap_or_else(|| "–".into()),
        f.cost_per_day.map(|c| format!(" · {}{:.2}/day", f.currency, c)).unwrap_or_default()
    );
    w::cols(ui, 4, 14.0, |i, ui| match i {
        0 => w::stat(ui, &p, "Total hashrate", &hv, hu, &format!("{} miner{} hashing", f.online, if f.online == 1 { "" } else { "s" }), None),
        1 => w::stat(ui, &p, "Power", &fmt::num(Some(f.power), 1), "W", &power_sub, None),
        2 => w::stat(ui, &p, "Best difficulty", &fmt::diff(f.best_diff), "", "across all miners", None),
        _ => w::stat(
            ui,
            &p,
            "Shares",
            &format!("{}", f.accepted as u64),
            "",
            &format!("{} rejected · {:.2}%{}", f.rejected as u64, rej, f.hottest.map(|t| format!(" · hottest {t:.0}°C")).unwrap_or_default()),
            None,
        ),
    });
    ui.add_space(14.0);

    // network & odds
    let market = app.engine.market.read().unwrap().clone();
    let net_diff = app.miners.iter().filter_map(|m| m.snap().and_then(|s| s.network_diff)).fold(0.0, f64::max);
    let height = app.miners.iter().filter_map(|m| m.snap().and_then(|s| s.block_height)).fold(0.0, f64::max);
    let odds = axe_core::market::odds_per_day(f.hashrate, net_diff);
    // what the fleet would earn on a pay-per-share pool (block subsidy only)
    let sats_day = if net_diff > 0.0 { f.hashrate * 1e9 * 86_400.0 / (net_diff * 4_294_967_296.0) * 312_500_000.0 } else { 0.0 };
    let usd = market.as_ref().and_then(|m| m.usd);
    w::cols(ui, 4, 14.0, |i, ui| match i {
        0 => w::card(ui, &p, |ui| {
            ui.set_min_height(92.0);
            w::h3(ui, &p, "Bitcoin");
            match market.as_ref().and_then(|m| m.usd) {
                Some(usd) => {
                    w::big(ui, &p, &format!("${:.0}", usd), "", None);
                    let eur = market.as_ref().and_then(|m| m.eur).map(|e| format!("€{e:.0} · ")).unwrap_or_default();
                    let fee = market.as_ref().and_then(|m| m.fee_fast).map(|x| format!("fees {x:.0} sat/vB")).unwrap_or_default();
                    w::sub(ui, &p, format!("{eur}{fee}"));
                }
                None => {
                    w::big(ui, &p, "–", "", None);
                    w::sub(ui, &p, if app.setting("market") == "0" { "price lookup is off" } else { "fetching from mempool.space…" });
                }
            }
        }),
        1 => w::card(ui, &p, |ui| {
            ui.set_min_height(92.0);
            w::h3(ui, &p, "Chain");
            let h = market.as_ref().and_then(|m| m.height).unwrap_or(height);
            w::big(ui, &p, &if h > 0.0 { format!("{}", h as u64) } else { "–".into() }, "", None);
            let adj = market.as_ref().and_then(|m| m.retarget_pct.zip(m.retarget_blocks)).map(|(pc, b)| format!(" · next adj {pc:+.1}% in {b:.0} blocks")).unwrap_or_default();
            w::sub(ui, &p, format!("difficulty {}{adj}", fmt::diff(net_diff)));
        }),
        2 => w::card(ui, &p, |ui| {
            ui.set_min_height(92.0);
            w::h3(ui, &p, "Earnings");
            if sats_day > 0.0 {
                w::big(ui, &p, &format!("{:.0}", sats_day), "sats/day", Some(p.warn));
                let fiat = usd.map(|u| format!("≈ ${:.2}/day", sats_day / 1e8 * u)).unwrap_or_default();
                let cost = f.cost_per_day.map(|c| format!(" · power {}{:.2}", f.currency, c)).unwrap_or_default();
                w::sub(ui, &p, format!("{fiat}{cost} on a pay-per-share pool"));
            } else {
                w::big(ui, &p, "–", "", None);
                w::sub(ui, &p, "needs a hashing miner");
            }
        }),
        _ => w::card(ui, &p, |ui| {
            ui.set_min_height(92.0);
            w::h3(ui, &p, "Solo odds");
            match odds {
                Some(o) => {
                    let year = 1.0 - (1.0 - o).powf(365.0);
                    w::big(ui, &p, &format!("1 in {}", fmt_big(1.0 / o)), "per day", None);
                    w::sub(ui, &p, format!("{:.4}% chance this year", year * 100.0));
                }
                None => {
                    w::big(ui, &p, "–", "", None);
                    w::sub(ui, &p, "needs a hashing miner");
                }
            }
        }),
    });
    ui.add_space(14.0);

    // fleet health: who needs a look
    if !app.health.is_empty() {
        let mut list: Vec<axe_core::MinerHealth> = app.health.values().cloned().collect();
        list.sort_by_key(|h| h.report.score);
        let sick: Vec<&axe_core::MinerHealth> = list.iter().filter(|h| h.report.level != axe_core::health::Level::Info).collect();
        let updates = list.iter().filter(|h| h.update.is_some()).count();
        let ok = list.len() - sick.len();
        let mut go = None;
        w::card(ui, &p, |ui| {
            w::h3_row(ui, &p, "Fleet health", |ui| {
                let mut s = format!("{ok} healthy");
                if !sick.is_empty() {
                    s.push_str(&format!(" · {} need{} a look", sick.len(), if sick.len() == 1 { "s" } else { "" }));
                }
                if updates > 0 {
                    s.push_str(&format!(" · {updates} firmware update{}", if updates == 1 { "" } else { "s" }));
                }
                ui.label(RichText::new(s).size(12.0).color(p.dim));
            });
            ui.add_space(4.0);
            if sick.is_empty() {
                ui.label(RichText::new(format!("✔  All {} miner{} running well.", list.len(), if list.len() == 1 { " is" } else { "s are" })).font(bold(14.0)).color(p.good));
                return;
            }
            for (i, h) in sick.iter().take(6).enumerate() {
                if i > 0 {
                    let r = ui.available_rect_before_wrap();
                    ui.painter().hline(r.x_range(), r.top(), egui::Stroke::new(1.0, p.line));
                    ui.add_space(4.0);
                }
                let top: Vec<&axe_core::health::Issue> = h.report.issues.iter().filter(|x| x.level != axe_core::health::Level::Info).collect();
                let resp = ui.horizontal(|ui| {
                    w::score(ui, &p, Some(h), false);
                    ui.label(RichText::new(&h.name).font(bold(14.0)));
                    let more = if top.len() > 1 { format!(" (+{} more)", top.len() - 1) } else { String::new() };
                    ui.add(egui::Label::new(RichText::new(format!("{}{more}", top.first().map(|x| x.title.as_str()).unwrap_or(""))).color(p.dim)).truncate());
                });
                let hit = ui.interact(resp.response.rect, ui.scope_id().with(("attn", h.id)), Sense::click());
                if hit.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if hit.clicked() {
                    go = Some(h.id);
                }
                ui.add_space(2.0);
            }
        });
        if let Some(id) = go {
            app.page = Page::Miner(id);
        }
        ui.add_space(18.0);
    }

    // miner tiles
    ui.horizontal(|ui| {
        w::h3(ui, &p, "Miners");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Label::new(RichText::new("Manage").size(12.0).color(p.dim).underline()).sense(Sense::click())).clicked() {
                app.page = Page::Swarm;
            }
        });
    });
    ui.add_space(6.0);
    let n = ((ui.available_width() + 14.0) / 300.0).floor().max(1.0) as usize;
    let miners = app.miners.clone();
    let sparks: std::collections::HashMap<i64, Vec<f64>> = miners
        .iter()
        .map(|m| (m.row.id, app.history(now, Some(m.row.id), "6h").iter().filter_map(|x| x.hashrate).collect()))
        .collect();
    for chunk in miners.chunks(n) {
        let mut go = None;
        w::cols(ui, n, 14.0, |i, ui| {
            let Some(m) = chunk.get(i) else { return };
            let s = m.snap();
            let r = w::card(ui, &p, |ui| {
                ui.horizontal(|ui| {
                    w::dot(ui, if m.online() { p.good } else if s.is_some() { p.bad } else { p.warn }, m.online());
                    // leave room for the status pill so the name truncates instead of pushing it out
                    let name_w = (ui.available_width() - 110.0).max(40.0);
                    ui.allocate_ui_with_layout(Vec2::new(name_w, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_width(name_w);
                        ui.add(egui::Label::new(RichText::new(m.name()).font(bold(15.0))).truncate());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| status_pill(ui, app, m));
                });
                let (v, u) = fmt::hash(if m.online() { s.and_then(|s| s.hashrate) } else { None });
                ui.horizontal(|ui| {
                    w::big(ui, &p, &v, u, None);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        w::spark(ui, &p, sparks.get(&m.row.id).map(Vec::as_slice).unwrap_or(&[]), Vec2::new(96.0, 30.0));
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if m.row.model.is_empty() { "Unknown" } else { &m.row.model }).size(12.0).color(p.dim));
                    kind_tag(ui, app, &m.row.kind);
                    ui.label(RichText::new(&m.row.ip).size(12.0).color(p.dim));
                });
                ui.add_space(6.0);
                let cw = (ui.available_width() - 20.0) / 3.0 - 16.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    w::mini(ui, &p, "Temp", &format!("{}°", fmt::num(s.and_then(|s| s.temp), 1)), Some(w::temp_color(&p, s.and_then(|s| s.temp))), cw);
                    let wall = m.live.wall;
                    w::mini(ui, &p, if wall.is_some() { "Wall" } else { "Power" }, &format!("{} W", fmt::num(wall.or(s.and_then(|s| s.power)), 1)), None, cw);
                    let up = if m.online() { fmt::uptime(s.and_then(|s| s.uptime)) } else if m.live.last_seen > 0 { fmt::ago(m.live.last_seen) } else { "never".into() };
                    w::mini(ui, &p, if m.online() { "Uptime" } else { "Seen" }, &up, None, cw);
                });
            });
            let resp = ui.interact(r.response.rect, ui.scope_id().with(("tile", m.row.id)), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                go = Some(m.row.id);
            }
        });
        if let Some(id) = go {
            app.page = Page::Miner(id);
        }
        ui.add_space(14.0);
    }

    let events = app.events.clone();
    w::card(ui, &p, |ui| {
        w::h3(ui, &p, "Activity");
        ui.add_space(4.0);
        events_list(ui, app, &events, "Events show up here: miners going offline, restarts, new best shares, blocks.");
    });
}

fn fmt_big(x: f64) -> String {
    if x >= 1e9 {
        format!("{:.1}B", x / 1e9)
    } else if x >= 1e6 {
        format!("{:.1}M", x / 1e6)
    } else if x >= 1e3 {
        format!("{:.0}K", x / 1e3)
    } else {
        format!("{x:.0}")
    }
}
