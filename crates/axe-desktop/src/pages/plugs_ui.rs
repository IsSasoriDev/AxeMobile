//! Desktop: smart plugs that measure a miner's power at the wall.

use eframe::egui::{self, RichText};

use crate::app::{App, Tone};
use crate::jobs::{self, Job};
use crate::widgets::{self as w, bold};

#[derive(Default)]
pub struct PlugsState {
    pub adding: bool,
    pub kind_tapo: bool,
    pub server: String,
    pub nodes: Option<Vec<(i64, u32, String)>>,
    pub pick: Option<usize>,
    pub code: String,
    pub ip: String,
    pub user: String,
    pub pass: String,
    pub name: String,
    pub miner: Option<i64>,
    pub find: Option<Job<Result<Vec<(i64, u32, String)>, String>>>,
    pub job: Option<Job<Result<String, String>>>,
}

pub fn card(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let p = app.pal;
    if let Some(r) = jobs::poll(&mut app.st.plugs.find) {
        match r {
            Ok(list) => {
                if list.is_empty() {
                    app.toast("The Matter Server has no plugs that measure power yet. Pair one first.", Tone::Info);
                }
                app.st.plugs.pick = (list.len() == 1).then_some(0);
                app.st.plugs.nodes = Some(list);
            }
            Err(e) => app.toast(e, Tone::Err),
        }
    }
    if let Some(r) = jobs::poll(&mut app.st.plugs.job) {
        match r {
            Ok(m) => {
                app.toast(m, Tone::Ok);
                app.st.plugs.adding = false;
                app.refresh_now();
            }
            Err(e) => app.toast(e, Tone::Err),
        }
    }
    if app.st.plugs.server.is_empty() {
        app.st.plugs.server = app.setting("matter_url");
    }
    let plugs = app.engine.db.plugs().unwrap_or_default();
    let live = app.engine.plug_live.read().unwrap().clone();
    let miners: Vec<(i64, String)> = app.miners.iter().map(|m| (m.row.id, m.name())).collect();
    let mut link: Option<(i64, Option<i64>)> = None;
    let mut remove: Option<i64> = None;
    w::card(ui, &p, |ui| {
        w::h3_row(ui, &p, "Smart plugs", |ui| {
            if w::small(ui, &p, if app.st.plugs.adding { "Close" } else { "Add a plug" }).clicked() {
                app.st.plugs.adding = !app.st.plugs.adding;
            }
        });
        if plugs.is_empty() && !app.st.plugs.adding {
            ui.label(RichText::new("Put a miner on an energy-monitoring smart plug (Matter, or Tapo directly) to see what it draws at the wall, PSU losses included.").size(12.0).color(p.dim));
        }
        for pl in &plugs {
            let l = live.get(&pl.id).cloned().unwrap_or_default();
            ui.horizontal(|ui| {
                w::dot(ui, if l.online { p.good } else if !l.error.is_empty() { p.bad } else { p.warn }, l.online);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(if pl.name.is_empty() { format!("Plug {}", pl.id) } else { pl.name.clone() }).font(bold(13.5)));
                    let what = if pl.kind == axe_core::plugs::MATTER { format!("Matter node {}", pl.node) } else { format!("Tapo · {}", pl.address) };
                    ui.label(RichText::new(if l.error.is_empty() { what } else { format!("{what} · {}", l.error) }).size(11.5).color(p.dim));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if w::confirm_button(ui, &p, true, "Remove", "Remove?") {
                        remove = Some(pl.id);
                    }
                    let cur = pl.miner_id;
                    let label = cur.and_then(|id| miners.iter().find(|m| m.0 == id).map(|m| m.1.clone())).unwrap_or_else(|| "Not linked".into());
                    let mut pick = cur;
                    egui::ComboBox::from_id_salt(("plug-link", pl.id)).selected_text(label).show_ui(ui, |ui| {
                        ui.selectable_value(&mut pick, None, "Not linked");
                        for (id, n) in &miners {
                            ui.selectable_value(&mut pick, Some(*id), n);
                        }
                    });
                    if pick != cur {
                        link = Some((pl.id, pick));
                    }
                    ui.label(RichText::new(l.watts.map(|x| format!("{x:.1} W")).unwrap_or_else(|| "–".into())).font(bold(15.0)));
                });
            });
            ui.add_space(4.0);
        }
        if app.st.plugs.adding {
            add_form(app, ui, ctx, &miners);
        }
    });
    if let Some((id, m)) = link {
        let _ = app.engine.db.link_plug(id, m, None);
        app.engine.wake.notify_one();
        app.refresh_now();
    }
    if let Some(id) = remove {
        let _ = app.engine.db.delete_plug(id);
        app.engine.plug_live.write().unwrap().remove(&id);
        app.refresh_now();
    }
    ui.add_space(14.0);
}

fn add_form(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context, miners: &[(i64, String)]) {
    let p = app.pal;
    let s = &mut app.st.plugs;
    ui.add_space(8.0);
    let mut tapo = s.kind_tapo;
    w::seg(ui, &p, &mut tapo, &[(false, "Matter"), (true, "Tapo (direct)")], true);
    s.kind_tapo = tapo;
    ui.add_space(4.0);
    let mut find = false;
    let mut pair = false;
    if !tapo {
        ui.label(RichText::new("Through a Matter Server (the one Home Assistant uses, or python-matter-server on its own). Any Matter plug with energy monitoring works, like the Tapo P110M.").size(12.0).color(p.dim));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut s.server).hint_text("ws://192.168.1.20:5580/ws").desired_width(ui.available_width() - 120.0));
            if w::small(ui, &p, if s.find.is_some() { "Looking…" } else { "Find plugs" }).clicked() && s.find.is_none() {
                find = true;
            }
        });
        if let Some(nodes) = &s.nodes {
            ui.horizontal_wrapped(|ui| {
                for (i, (node, _, label)) in nodes.iter().enumerate() {
                    if w::button(ui, &p, if s.pick == Some(i) { w::Kind::Primary } else { w::Kind::Alt }, true, &format!("{label} #{node}")).clicked() {
                        s.pick = Some(i);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Not paired yet? Matter code").size(12.0).color(p.dim));
            ui.add(egui::TextEdit::singleline(&mut s.code).hint_text("11-digit code or MT:…").desired_width(200.0));
            if w::small(ui, &p, "Pair").clicked() && s.code.trim().len() >= 8 && s.job.is_none() {
                pair = true;
            }
        });
        ui.label(RichText::new("If the plug is already in the Tapo app or another hub, get a fresh code there with \"Share\" / \"Add to another ecosystem\".").size(11.5).color(p.dim));
    } else {
        ui.label(RichText::new("Talks to a Tapo energy plug (P110, P110M, P115…) on your network. The plug checks your Tapo account login itself, so it needs your Tapo email and password.").size(12.0).color(p.dim));
        w::cols(ui, 3, 10.0, |i, ui| {
            let (label, v, secret) = match i {
                0 => ("Plug IP address", &mut s.ip, false),
                1 => ("Tapo email", &mut s.user, false),
                _ => ("Tapo password", &mut s.pass, true),
            };
            ui.label(RichText::new(label).size(12.0).color(p.dim));
            ui.add(egui::TextEdit::singleline(v).password(secret).desired_width(f32::INFINITY));
        });
    }
    ui.add_space(6.0);
    let mut add = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Name").size(12.0).color(p.dim));
        ui.add(egui::TextEdit::singleline(&mut s.name).hint_text("optional").desired_width(160.0));
        ui.label(RichText::new("Measures").size(12.0).color(p.dim));
        let label = s.miner.and_then(|id| miners.iter().find(|m| m.0 == id).map(|m| m.1.clone())).unwrap_or_else(|| "Not linked yet".into());
        egui::ComboBox::from_id_salt("plug-new-miner").selected_text(label).show_ui(ui, |ui| {
            ui.selectable_value(&mut s.miner, None, "Not linked yet");
            for (id, n) in miners {
                ui.selectable_value(&mut s.miner, Some(*id), n);
            }
        });
        let ready = if s.kind_tapo { !s.ip.trim().is_empty() && !s.user.trim().is_empty() && !s.pass.is_empty() } else { s.pick.is_some() };
        if w::primary(ui, &p, if s.job.is_some() { "Working…" } else { "Add" }).clicked() && ready && s.job.is_none() {
            add = true;
        }
    });
    let e = app.engine.clone();
    if find {
        let url = s.server.trim().to_string();
        let _ = app.engine.db.set_setting("matter_url", &url);
        app.st.plugs.find = Some(app.spawn(ctx, async move { axe_core::plugs::matter_list(&url).await.map_err(|x| x.to_string()) }));
    } else if pair {
        let (url, code) = (s.server.trim().to_string(), s.code.trim().to_string());
        s.code.clear();
        app.st.plugs.job = Some(app.spawn(ctx, async move { axe_core::plugs::matter_pair(&url, &code).await.map(|n| format!("Paired as node {n}. Press Find plugs.")).map_err(|x| x.to_string()) }));
    } else if add {
        let mut plug = axe_core::db::Plug { name: s.name.trim().to_string(), miner_id: s.miner, ..Default::default() };
        if s.kind_tapo {
            plug.kind = axe_core::plugs::TAPO.into();
            plug.address = s.ip.trim().to_string();
            plug.user = s.user.trim().to_string();
            plug.pass = s.pass.clone();
            if plug.name.is_empty() {
                plug.name = format!("Tapo {}", plug.address);
            }
        } else if let (Some(i), Some(nodes)) = (s.pick, s.nodes.as_ref()) {
            let (node, ep, label) = nodes[i].clone();
            plug.kind = axe_core::plugs::MATTER.into();
            plug.address = s.server.trim().to_string();
            plug.node = node;
            plug.endpoint = ep as i64;
            if plug.name.is_empty() {
                plug.name = label;
            }
        }
        app.st.plugs.job = Some(app.spawn(ctx, async move {
            // one good reading first, so a typo shows up at once
            let r = axe_core::plugs::read(&e.tapo, &plug).await.map_err(|x| x.to_string())?;
            let id = e.db.add_plug(&plug).map_err(|x| x.to_string())?;
            if let Some(m) = plug.miner_id {
                let _ = e.db.link_plug(id, Some(m), None);
            }
            e.wake.notify_one();
            Ok(format!("Added, reading {}", r.watts.map(|w| format!("{w:.1} W")).unwrap_or_else(|| "no power yet".into())))
        }));
    }
}
