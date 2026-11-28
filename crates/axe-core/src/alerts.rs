//! Phone alerts: the activity feed sent to Telegram, Discord and ntfy, plus
//! a daily summary.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Result};
use serde_json::json;

use crate::db::{self, Event};
use crate::Engine;

/// Every kind of event that can be sent, with the label the settings show.
pub const KINDS: &[(&str, &str)] = &[
    ("offline", "Miner offline"),
    ("online", "Back online"),
    ("hot", "Running hot"),
    ("drop", "Hashrate dropped"),
    ("fault", "Fault"),
    ("reboot", "Rebooted on its own"),
    ("health", "Health problem"),
    ("recovery", "Auto-recovery acted"),
    ("schedule", "Power schedule changed"),
    ("best", "New best share"),
    ("block", "Block found"),
];

pub const DEFAULT_KINDS: &str = "offline,hot,fault,reboot,health,recovery,best,block";

#[derive(Debug, Clone, Default)]
pub struct Channels {
    pub telegram_token: String,
    pub telegram_chat: String,
    pub discord: String,
    pub ntfy: String,
}

impl Channels {
    pub fn from(e: &Engine) -> Self {
        Self {
            telegram_token: e.setting("alert_telegram_token").trim().to_string(),
            telegram_chat: e.setting("alert_telegram_chat").trim().to_string(),
            discord: e.setting("alert_discord").trim().to_string(),
            ntfy: e.setting("alert_ntfy").trim().to_string(),
        }
    }

    pub fn any(&self) -> bool {
        (!self.telegram_token.is_empty() && !self.telegram_chat.is_empty()) || !self.discord.is_empty() || !self.ntfy.is_empty()
    }
}

fn emoji(kind: &str) -> &'static str {
    match kind {
        "block" => "🎉",
        "best" => "⭐",
        "offline" | "fault" => "🔴",
        "online" => "🟢",
        "hot" => "🔥",
        "drop" | "health" => "⚠️",
        "reboot" => "🔁",
        "recovery" => "🛠️",
        "schedule" => "🕒",
        _ => "ℹ️",
    }
}

/// Sends one message to every channel that's set up. Returns the errors.
pub async fn send(e: &Engine, ch: &Channels, title: &str, body: &str, urgent: bool) -> Vec<String> {
    let http = e.client.http();
    let mut errs = vec![];
    if !ch.telegram_token.is_empty() && !ch.telegram_chat.is_empty() {
        let r = http
            .post(format!("https://api.telegram.org/bot{}/sendMessage", ch.telegram_token))
            .json(&json!({"chat_id": ch.telegram_chat, "text": format!("{title}\n{body}"), "disable_web_page_preview": true}))
            .send()
            .await;
        if let Err(x) = check(r).await {
            errs.push(format!("Telegram: {x}"));
        }
    }
    if !ch.discord.is_empty() {
        let text: String = format!("**{title}**\n{body}").chars().take(1900).collect();
        let r = http.post(&ch.discord).json(&json!({"content": text, "username": "AxeMobile"})).send().await;
        if let Err(x) = check(r).await {
            errs.push(format!("Discord: {x}"));
        }
    }
    if !ch.ntfy.is_empty() {
        let url = if ch.ntfy.starts_with("http") { ch.ntfy.clone() } else { format!("https://ntfy.sh/{}", ch.ntfy) };
        // ntfy takes the title as a header, so keep it to ASCII
        let ascii: String = title.chars().filter(|c| c.is_ascii()).collect();
        let r = http
            .post(url)
            .header("Title", ascii.trim())
            .header("Priority", if urgent { "high" } else { "default" })
            .header("Tags", "pick")
            .body(body.to_string())
            .send()
            .await;
        if let Err(x) = check(r).await {
            errs.push(format!("ntfy: {x}"));
        }
    }
    errs
}

async fn check(r: reqwest::Result<reqwest::Response>) -> Result<()> {
    let r = r?;
    if !r.status().is_success() {
        let code = r.status().as_u16();
        let text: String = r.text().await.unwrap_or_default().chars().take(160).collect();
        bail!("HTTP {code} {text}");
    }
    Ok(())
}

fn enabled(e: &Engine) -> Vec<String> {
    e.setting("alert_kinds").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn format(ev: &Event) -> (String, String) {
    let label = KINDS.iter().find(|(k, _)| *k == ev.kind).map(|(_, l)| *l).unwrap_or("AxeMobile");
    (format!("{} {label}", emoji(&ev.kind)), ev.message.clone())
}

/// Local hour and day for the user's time zone (`tz_offset`, minutes east of UTC).
pub fn local(e: &Engine, ts: i64) -> (i64, i64) {
    let off: i64 = e.setting("tz_offset").parse().unwrap_or(0);
    let t = ts + off * 60;
    (t.rem_euclid(86_400) / 3600, t.div_euclid(86_400))
}

pub fn summary_text(e: &Engine) -> String {
    let f = e.fleet();
    let off: i64 = e.setting("tz_offset").parse().unwrap_or(0) * 60;
    let mut s = format!(
        "{}/{} online · {} · {:.0} W",
        f.online,
        f.total,
        crate::fmt_hash(f.hashrate),
        f.power
    );
    if let Ok(r) = crate::report::build(e, 1, off, None) {
        let t = r.total;
        s.push_str(&format!(
            "\nToday: {} average, {:.2} kWh{}, uptime {}, {} unplanned reboot{}",
            crate::fmt_hash(t.hashrate),
            t.energy_kwh,
            t.cost.map(|c| format!(" ({}{c:.2})", r.currency)).unwrap_or_default(),
            t.availability.map(|a| format!("{:.1}%", a * 100.0)).unwrap_or_else(|| "–".into()),
            t.reboots,
            if t.reboots == 1 { "" } else { "s" }
        ));
    }
    s.push_str(&format!("\nBest share ever: {}", crate::fmt_diff(f.best_diff)));
    let sick: Vec<String> = e
        .health()
        .into_iter()
        .filter(|h| h.report.level != crate::health::Level::Info)
        .map(|h| format!("{}: {}", h.name, h.report.issues.first().map(|i| i.title.as_str()).unwrap_or("")))
        .collect();
    if sick.is_empty() {
        s.push_str("\nAll miners healthy.");
    } else {
        s.push_str(&format!("\nNeeds a look:\n- {}", sick.join("\n- ")));
    }
    s
}

/// Watches the activity feed and sends what's switched on.
pub async fn run(e: Arc<Engine>) {
    let mut last = e.db.last_event_id().unwrap_or(0);
    loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let ch = Channels::from(&e);
        if !ch.any() {
            last = e.db.last_event_id().unwrap_or(last);
            continue;
        }
        let kinds = enabled(&e);
        let evs = e.db.events_after(last, 50).unwrap_or_default();
        // a burst (say, the whole fleet dropping off) goes out as one message
        let mut batch: Vec<(String, String, bool)> = vec![];
        for ev in &evs {
            last = last.max(ev.id);
            if kinds.iter().any(|k| *k == ev.kind) {
                let (t, b) = format(ev);
                batch.push((t, b, matches!(ev.kind.as_str(), "block" | "offline" | "fault")));
            }
        }
        if batch.len() > 3 {
            let urgent = batch.iter().any(|b| b.2);
            let body = batch.iter().map(|(t, b, _)| format!("{t}: {b}")).collect::<Vec<_>>().join("\n");
            let _ = send(&e, &ch, &format!("AxeMobile: {} events", batch.len()), &body, urgent).await;
        } else {
            for (t, b, u) in batch {
                for err in send(&e, &ch, &t, &b, u).await {
                    tracing::warn!("alert: {err}");
                }
            }
        }

        // daily summary at the chosen hour, once a day
        if e.setting("alert_summary") == "1" {
            let (hour, day) = local(&e, db::now());
            let want: i64 = e.setting("alert_summary_hour").parse().unwrap_or(20);
            let sent: i64 = e.setting("alert_summary_day").parse().unwrap_or(0);
            if hour == want && sent != day {
                let _ = e.db.set_setting("alert_summary_day", &day.to_string());
                let _ = send(&e, &ch, "📊 AxeMobile daily summary", &summary_text(&e), false).await;
            }
        }
    }
}
