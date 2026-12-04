use eframe::egui::{self, RichText, Sense, Vec2};

use crate::app::{App, Page, Tone};
use crate::fmt;
use crate::widgets::{self as w, bold, ic, icon_font, Series};

use super::{events_list, kind_tag, status_pill, LoginState, RANGES};

pub fn show(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, now: f64, id: i64) {
    let p = app.pal;
    let Some(m) = app.miner(id).cloned() else {
        w::card(ui, &p, |ui| {
            ui.label("That miner is not in the list any more.");
            if w::alt(ui, &p, "Back to dashboard").clicked() {
                app.page = Page::Dashboard;
            }
        });
        return;
    };
    let s = m.snap().cloned();
    let online = m.online();
    let health = app.health.get(&id).cloned();

    ui.horizontal(|ui| {
        if ui.add(egui::Label::new(RichText::new(ic::BACK).font(icon_font(18.0)).color(p.dim)).sense(Sense::click())).on_hover_text("Back").clicked() {
            app.page = Page::Dashboard;
        }
        ui.add_space(4.0);
        ui.label(RichText::new(m.name()).font(bold(22.0)));
        if ui.add(egui::Label::new(RichText::new(ic::EDIT).font(icon_font(14.0)).color(p.dim)).sense(Sense::click())).on_hover_text("Rename").clicked() {
            app.st.rename = Some((id, m.row.name.clone()));
        }
        ui.label(RichText::new(format!("{} · {}", m.row.model, m.row.ip)).size(13.0).color(p.dim));
        if ui.add(egui::Label::new(RichText::new(if m.row.grp.is_empty() { "＋ group".to_string() } else { m.row.grp.clone() }).size(12.0).color(p.pri)).sense(Sense::click())).on_hover_text("Set the group").clicked() {
            app.st.set_group = Some((vec![id], m.row.grp.clone()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            status_pill(ui, app, &m);
            kind_tag(ui, app, &m.row.kind);
        });
    });
    ui.add_space(14.0);

    if m.needs_login() {
        notice(ui, &p, p.violet, "This miner has two-factor login on. Log in so AxeMobile can read and change it.");
        if w::primary(ui, &p, &format!("{}  Log in", ic::LOCK)).clicked() {
            app.st.login = Some(LoginState { miner: id, code: String::new(), err: String::new(), job: None });
        }
        ui.add_space(12.0);
    } else if !m.live.online && m.live.fails > 0 {
        notice(ui, &p, p.bad, &format!("Not answering{}. The last data is shown below.", if m.live.error.is_empty() { String::new() } else { format!(": {}", m.live.error) }));
    }
    if let Some(f) = s.as_ref().map(|s| s.fault.clone()).filter(|f| !f.is_empty()) {
        notice(ui, &p, p.bad, &format!("Fault: {f}"));
    }

    let hist = app.history(now, Some(id), app.st.miner_range);
    let avail = ui.available_width();
    let hero_id = egui::Id::unique("miner-hero-h");
    let hero_h: f32 = ui.ctx().data(|d| d.get_temp(hero_id)).unwrap_or(0.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        ui.allocate_ui_with_layout(Vec2::new(250.0, 0.0), egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.set_width(250.0);
            w::card(ui, &p, |ui| {
                ui.set_min_height((hero_h - 32.0).max(0.0));
                ui.vertical_centered(|ui| {
                    ui.add_space(((hero_h - 32.0 - 210.0) / 2.0).max(0.0));
                    let sub = s.as_ref().and_then(|s| s.expected).map(|e| format!("expected {}", fmt::hash_str(Some(e)))).unwrap_or_else(|| "hashrate".into());
                    let max = s.as_ref().map(|s| s.expected.unwrap_or(0.0).max(s.hashrate.unwrap_or(0.0))).unwrap_or(1.0).max(1.0);
                    w::gauge(ui, &p, if online { s.as_ref().and_then(|s| s.hashrate) } else { None }, max, &sub);
                });
            });
        });
        let cw = avail - 264.0;
        ui.allocate_ui_with_layout(Vec2::new(cw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(cw);
            let hr = w::card_ex(ui, &p, true, |ui| {
                let mut r = app.st.miner_range;
                let mut se = app.st.miner_series;
                w::h3_row(ui, &p, "History", |ui| {
                    w::seg(ui, &p, &mut r, &RANGES, true);
                    w::seg(ui, &p, &mut se, &[(Series::Hashrate, "Hashrate"), (Series::Temp, "Temp"), (Series::Power, "Power")], true);
                });
                app.st.miner_range = r;
                app.st.miner_series = se;
                ui.add_space(4.0);
                w::chart(ui, &p, &hist, se, (se == Series::Hashrate).then_some(Series::Temp), 186.0);
            });
            ui.ctx().data_mut(|d| d.insert_temp(hero_id, hr.response.rect.height()));
        });
    });
    ui.add_space(14.0);

    let g = |f: fn(&axe_core::Snapshot) -> Option<f64>| s.as_ref().and_then(f);
    let temp = g(|s| s.temp);
    let vr = g(|s| s.vr_temp);
    // a linked smart plug's wall reading wins: it includes the power supply's losses
    let wall = m.live.wall;
    let watts = wall.or(g(|s| s.power));
    let eff = match (watts, g(|s| s.hashrate)) {
        (Some(pw), Some(h)) if h > 0.0 => Some(pw / (h / 1000.0)),
        _ => None,
    };
    w::cols(ui, 4, 14.0, |i, ui| {
        w::card(ui, &p, |ui| {
            ui.set_min_height(104.0);
            match i {
                0 => {
                    w::h3(ui, &p, "ASIC temp");
                    w::big(ui, &p, &fmt::num(temp, 1), "°C", Some(w::temp_color(&p, temp)));
                    w::bar(ui, &p, (temp.unwrap_or(0.0) / 85.0) as f32, Some(w::temp_color(&p, temp)));
                }
                1 => {
                    w::h3(ui, &p, "VR temp");
                    w::big(ui, &p, &fmt::num(vr, 1), "°C", Some(w::temp_color(&p, vr.map(|v| v - 15.0))));
                    w::bar(ui, &p, (vr.unwrap_or(0.0) / 110.0) as f32, None);
                }
                2 => {
                    w::h3(ui, &p, if wall.is_some() { "Power at the wall" } else { "Power" });
                    w::big(ui, &p, &fmt::num(watts, 1), "W", None);
                    w::sub(ui, &p, format!("{} · {} V in", eff.map(|e| format!("{e:.1} J/TH")).unwrap_or_else(|| "–".into()), fmt::num(g(|s| s.vin), 2)));
                    if let (Some(wl), Some(own)) = (wall, g(|s| s.power)) {
                        w::sub(ui, &p, format!("The miner says {own:.1} W ({:.0}% lost in the power supply)", (wl - own) / wl * 100.0));
                    }
                }
                _ => {
                    w::h3(ui, &p, "Fan");
                    w::big(ui, &p, &g(|s| s.fan_rpm).map(|r| format!("{r:.0}")).unwrap_or_else(|| "–".into()), "RPM", None);
                    w::bar(ui, &p, (g(|s| s.fan_pct).unwrap_or(0.0) / 100.0) as f32, None);
                    w::sub(ui, &p, format!("{}%", fmt::num(g(|s| s.fan_pct), 0)));
                }
            }
        });
    });
    ui.add_space(14.0);

    // last 24 hours, from the local history
    let day_ago = axe_core::db::now() - 86_400;
    let since = day_ago.max(m.row.added_at);
    let (_, avg_h, peak_h, avg_t, max_t) = app.engine.db.summary(id, since).unwrap_or((0, None, None, None, None));
    let window = if since > day_ago { format!("since added, {}", fmt::ago(since)) } else { "last 24 hours".into() };
    w::cols(ui, 4, 14.0, |i, ui| match i {
        0 => w::stat(ui, &p, "Average hashrate", &fmt::hash(avg_h).0, fmt::hash(avg_h).1, &window, None),
        1 => w::stat(ui, &p, "Peak hashrate", &fmt::hash(peak_h).0, fmt::hash(peak_h).1, &window, None),
        2 => w::stat(ui, &p, "Average temp", &fmt::num(avg_t, 1), "°C", &max_t.map(|t| format!("hottest {t:.1}°C")).unwrap_or_default(), Some(w::temp_color(&p, avg_t))),
        _ => {
            let a = health.as_ref().and_then(|h| h.availability_24h);
            let reb = health.as_ref().map(|h| h.reboots_24h).unwrap_or(0);
            w::stat(
                ui,
                &p,
                "Uptime, 24 h",
                &a.map(|x| format!("{:.1}", x * 100.0)).unwrap_or_else(|| "–".into()),
                "%",
                &format!("{reb} unplanned reboot{}", if reb == 1 { "" } else { "s" }),
                Some(match a {
                    Some(x) if x >= 0.99 => p.good,
                    Some(x) if x >= 0.95 => p.warn,
                    Some(_) => p.bad,
                    None => p.dim,
                }),
            )
        }
    });
    ui.add_space(14.0);

    // health check and longer uptime
    super::tuner_ui::firmware_progress(app, ui, Some(id));
    let mut fw_update = false;
    w::cols(ui, 2, 14.0, |i, ui| {
        w::card(ui, &p, |ui| {
            ui.set_min_height(150.0);
            if i == 0 {
                w::h3_row(ui, &p, "Health", |ui| {
                    w::score(ui, &p, health.as_ref(), false);
                });
                ui.add_space(4.0);
                match &health {
                    Some(h) => w::issue_list(ui, &p, &h.report.issues, "Nothing to fix. It's running well."),
                    None => {
                        ui.label(RichText::new("Checking…").color(p.dim));
                    }
                }
                if let Some(u) = health.as_ref().and_then(|h| h.update.clone()).filter(|_| online) {
                    ui.add_space(6.0);
                    if w::confirm_button(ui, &p, true, &format!("Update firmware to {}", u.latest), "Start the update?") {
                        fw_update = true;
                    }
                }
            } else {
                w::h3(ui, &p, "Uptime");
                ui.add_space(4.0);
                let pc = |v: Option<f64>| v.map(|x| format!("{:.1}%", x * 100.0)).unwrap_or_else(|| "–".into());
                let h = health.clone();
                w::kv(ui, &p, "kv-up", &[
                    ("Last 24 hours", pc(h.as_ref().and_then(|h| h.availability_24h))),
                    ("Last 7 days", pc(h.as_ref().and_then(|h| h.availability_7d))),
                    ("Last 30 days", pc(h.as_ref().and_then(|h| h.availability_30d))),
                    ("Unplanned reboots, 7 days", h.as_ref().map(|h| h.reboots_7d.to_string()).unwrap_or_else(|| "–".into())),
                ]);
                ui.add_space(6.0);
                if let Some(u) = h.as_ref().and_then(|h| h.update.clone()) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Firmware {} is out (running {}).", u.latest, u.current)).color(p.warn));
                        if w::small(ui, &p, "Release notes").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(&u.url));
                        }
                    });
                } else {
                    ui.label(RichText::new("Uptime is the share of AxeMobile's readings it answered. Restarts sent from AxeMobile don't count as reboots.").size(12.0).color(p.dim));
                }
            }
        });
    });
    ui.add_space(14.0);

    let acc = g(|s| s.accepted).unwrap_or(0.0);
    let rej = g(|s| s.rejected).unwrap_or(0.0);
    let rejp = if acc + rej > 0.0 { rej / (acc + rej) * 100.0 } else { 0.0 };
    let sn = s.clone().unwrap_or_default();
    w::cols(ui, 3, 14.0, |i, ui| {
        w::card(ui, &p, |ui| {
            ui.set_min_height(170.0);
            match i {
                0 => {
                    w::h3_row(ui, &p, "Now mining", |ui| {
                        w::dot(ui, if sn.pool_connected == Some(false) { p.bad } else if online { p.good } else { p.dim }, online);
                    });
                    let mut rows = vec![("Pool", if sn.pool_host.is_empty() { "–".into() } else { sn.pool_host.clone() })];
                    if !sn.pool_user.is_empty() {
                        rows.push(("Worker", sn.pool_user.clone()));
                    }
                    rows.extend([
                        ("Pool diff", fmt::diff(sn.pool_diff.unwrap_or(0.0))),
                        ("Accepted", format!("{}", acc as u64)),
                        ("Rejected", format!("{} ({rejp:.2}%)", rej as u64)),
                        ("Block", sn.block_height.map(|h| format!("{}", h as u64)).unwrap_or_else(|| "–".into())),
                    ]);
                    w::kv(ui, &p, "kv-pool", &rows);
                }
                1 => {
                    w::h3(ui, &p, "Best shares");
                    w::big(ui, &p, &fmt::diff(m.best()), "", Some(p.warn));
                    w::sub(ui, &p, "all time");
                    ui.add_space(8.0);
                    w::kv(ui, &p, "kv-best", &[
                        ("This session", fmt::diff(sn.session_best.unwrap_or(0.0))),
                        ("Network", fmt::diff(sn.network_diff.unwrap_or(0.0))),
                        ("Blocks found", format!("{}", m.row.blocks.max(sn.blocks.unwrap_or(0.0) as i64))),
                    ]);
                }
                _ => {
                    w::h3(ui, &p, "Device");
                    w::kv(ui, &p, "kv-dev", &[
                        ("Board", if sn.model.is_empty() { m.row.model.clone() } else { sn.model.clone() }),
                        ("ASIC", if sn.asic_model.is_empty() { "–".into() } else { format!("{}× {}", sn.asic_count.unwrap_or(1), sn.asic_model) }),
                        ("Clock", sn.freq.map(|f| format!("{f:.0} MHz @ {:.0} mV", sn.core_mv.unwrap_or(0.0))).unwrap_or_else(|| "–".into())),
                        ("Firmware", if sn.version.is_empty() { "–".into() } else { format!("{} {}", if m.row.kind == "axeforge" { "AxeForge" } else { "AxeOS" }, sn.version) }),
                        ("Uptime", fmt::uptime(sn.uptime)),
                        ("Wi-Fi", sn.rssi.map(|r| format!("{} {r:.0} dBm", sn.ssid)).unwrap_or_else(|| "–".into())),
                    ]);
                }
            }
        });
    });
    ui.add_space(14.0);

    if fw_update {
        super::tuner_ui::start_update(app, ctx, vec![id]);
    }

    // config backups
    let backups = app.engine.db.backups(id).unwrap_or_default();
    let mut take = false;
    let mut restore: Option<i64> = None;
    let mut copy: Option<i64> = None;
    let busy = app.st.backup_job.is_some();
    let many = app.miners.len() > 1;
    w::card(ui, &p, |ui| {
        w::h3_row(ui, &p, "Config backups", |ui| {
            if w::small(ui, &p, if busy { "Working…" } else { "Back up now" }).clicked() && !busy && online {
                take = true;
            }
        });
        ui.label(RichText::new("Pools and tuning, saved once a day and whenever you ask. Restore after a reflash, or copy to another miner. Pool passwords aren't readable, so they're left as they are.").size(12.0).color(p.dim));
        ui.add_space(6.0);
        if backups.is_empty() {
            ui.label(RichText::new("No backups yet.").color(p.dim));
        }
        for b in backups.iter().take(6) {
            ui.horizontal(|ui| {
                ui.label(format!("{} · {}", crate::fmt::date(b.ts), crate::fmt::ago(b.ts)));
                ui.label(RichText::new(&b.note).size(12.0).color(p.dim));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if many && w::small(ui, &p, "Copy to…").clicked() {
                        copy = Some(b.id);
                    }
                    if w::confirm_button(ui, &p, true, "Restore", "Restore it?") && !busy {
                        restore = Some(b.id);
                    }
                });
            });
        }
    });
    ui.add_space(14.0);
    if take {
        let (e, row) = (app.engine.clone(), m.row.clone());
        app.st.backup_job = Some(app.spawn(ctx, async move { axe_core::backup::take(&e, &row, "manual").await.map(|_| "Backed up".to_string()).map_err(|x| x.to_string()) }));
    }
    if let Some(bid) = restore {
        let (e, row) = (app.engine.clone(), m.row.clone());
        app.st.backup_job = Some(app.spawn(ctx, async move { axe_core::backup::restore(&e, bid, &row, axe_core::backup::What::default()).await.map_err(|x| x.to_string()) }));
    }
    if let Some(bid) = copy {
        app.st.copy_backup = Some((bid, vec![], true, true));
    }

    let events = app.engine.db.events(Some(id), 12).unwrap_or_default();
    w::cols(ui, 2, 14.0, |i, ui| {
        w::card(ui, &p, |ui| {
            ui.set_min_height(150.0);
            if i == 0 {
                w::h3(ui, &p, "Actions");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if w::alt(ui, &p, &format!("{}  Pools", ic::POOLS)).clicked() {
                        app.st.pools.sel = Some(id);
                        app.page = Page::Pools;
                    }
                    if w::alt(ui, &p, &format!("{}  Tuning", ic::TUNE)).clicked() {
                        app.st.tuning.sel = Some(id);
                        app.page = Page::Tuning;
                    }
                    if w::alt(ui, &p, &format!("{}  Open miner page", ic::OPEN)).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(format!("http://{}/", m.row.ip)));
                    }
                    if w::confirm_button(ui, &p, false, &format!("{}  Restart", ic::RESTART), "Click again to restart") {
                        super::restart(app, ctx, id);
                    }
                });
                ui.add_space(14.0);
                if w::confirm_button(ui, &p, true, "Remove from AxeMobile", "Remove it and delete its history?") {
                    let _ = app.engine.db.delete_miner(id);
                    app.engine.live.write().unwrap().remove(&id);
                    app.refresh_now();
                    app.toast(format!("Removed {}", m.name()), Tone::Info);
                    app.page = Page::Swarm;
                }
            } else {
                w::h3(ui, &p, "Activity");
                ui.add_space(4.0);
                events_list(ui, app, &events, "Nothing yet.");
            }
        });
    });
}

pub fn notice(ui: &mut egui::Ui, p: &crate::theme::Pal, color: egui::Color32, text: &str) {
    egui::Frame::new()
        .fill(crate::theme::alpha(color, 0.12))
        .stroke(egui::Stroke::new(1.0, crate::theme::alpha(color, 0.5)))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(text).color(p.text));
        });
    ui.add_space(12.0);
}
