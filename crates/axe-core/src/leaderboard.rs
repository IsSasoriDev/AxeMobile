//! The shared leaderboard (opt-in). AxeMobile registers once, then every 30
//! minutes sends the fleet's name, hashrate, best share and block count. The
//! best AxePool share goes along as proof: its 80-byte header, which the
//! server hashes itself, so that board can't be faked by editing a number.
//! Leaving deletes the entry on the server.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use crate::Engine;

pub const DEFAULT_URL: &str = "https://axemobile-leaderboard.vercel.app";

fn base(e: &Engine) -> String {
    let u = e.setting("lb_url");
    let u = u.trim().trim_end_matches('/');
    if u.is_empty() { DEFAULT_URL.to_string() } else { u.to_string() }
}

fn bearer(e: &Engine) -> Option<String> {
    let (id, tok) = (e.setting("lb_id"), e.setting("lb_token"));
    (!id.is_empty() && !tok.is_empty()).then(|| format!("Bearer {id}.{tok}"))
}

async fn check(r: reqwest::Response) -> Result<Value> {
    let code = r.status();
    let v: Value = r.json().await.unwrap_or(Value::Null);
    if !code.is_success() {
        bail!("{}", v.get("error").and_then(|x| x.as_str()).map(String::from).unwrap_or_else(|| format!("HTTP {}", code.as_u16())));
    }
    Ok(v)
}

/// Signs this install up (once) and turns sending on.
pub async fn join(e: &Engine) -> Result<()> {
    if bearer(e).is_none() {
        let v = check(
            e.client
                .http()
                .post(format!("{}/api/register", base(e)))
                .json(&json!({"name": e.setting("lb_name"), "country": e.setting("lb_country")}))
                .send()
                .await?,
        )
        .await?;
        let id = v.get("id").and_then(|x| x.as_str()).ok_or_else(|| anyhow!("the server sent no id"))?;
        let tok = v.get("token").and_then(|x| x.as_str()).ok_or_else(|| anyhow!("the server sent no token"))?;
        e.db.set_setting("lb_id", id)?;
        e.db.set_setting("lb_token", tok)?;
    }
    e.db.set_setting("lb_enabled", "1")?;
    submit(e).await
}

/// Removes the entry from the server and forgets the install.
pub async fn leave(e: &Engine) -> Result<()> {
    if let Some(b) = bearer(e) {
        let _ = check(e.client.http().delete(format!("{}/api/me", base(e))).header("Authorization", b).send().await?).await;
    }
    e.db.set_setting("lb_enabled", "0")?;
    e.db.set_setting("lb_id", "")?;
    e.db.set_setting("lb_token", "")?;
    Ok(())
}

pub async fn submit(e: &Engine) -> Result<()> {
    let b = bearer(e).ok_or_else(|| anyhow!("not signed up"))?;
    let f = e.fleet();
    let miners = e.db.miners().unwrap_or_default();
    let blocks: i64 = miners.iter().map(|m| m.blocks).sum::<i64>() + e.db.pool_blocks(1000).map(|v| v.iter().filter(|x| x.result == "accepted").count() as i64).unwrap_or(0);
    let pool_best = e.db.pool_bests().ok().and_then(|v| v.first().map(|x| x.1)).unwrap_or(0.0);
    let proof = e.db.pool_best_proof().ok().flatten().map(|(diff, header)| json!({"diff": diff, "header": header}));
    let body = json!({
        "name": e.setting("lb_name"),
        "country": e.setting("lb_country"),
        "hashrate": (f.hashrate * 10.0).round() / 10.0,
        "best": f.best_diff.max(pool_best),
        "miners": f.total,
        "blocks": blocks,
        "proof": proof,
    });
    check(e.client.http().post(format!("{}/api/submit", base(e))).header("Authorization", b).json(&body).send().await?).await?;
    e.db.set_setting("lb_sent", &crate::db::now().to_string())?;
    Ok(())
}

/// One board from the server, with this install's own rank when it has one.
pub async fn top(e: &Engine, board: &str) -> Result<Value> {
    let mut q = vec![("board", board.to_string()), ("limit", "50".to_string())];
    let id = e.setting("lb_id");
    if !id.is_empty() {
        q.push(("me", id));
    }
    check(e.client.http().get(format!("{}/api/top", base(e))).query(&q).send().await?).await
}

pub async fn run(e: Arc<Engine>) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        if e.setting("lb_enabled") != "1" {
            continue;
        }
        let last: i64 = e.setting("lb_sent").parse().unwrap_or(0);
        if crate::db::now() - last < 30 * 60 {
            continue;
        }
        if let Err(x) = submit(&e).await {
            tracing::debug!("leaderboard: {x}");
            // don't retry every minute when the server is down
            let _ = e.db.set_setting("lb_sent", &(crate::db::now() - 25 * 60).to_string());
        }
    }
}
