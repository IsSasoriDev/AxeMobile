//! The `/api` router. Same routes on the desktop and on Umbrel.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

use crate::db::{self, Event, MinerRow};
use crate::miner::{PoolConfig, Snapshot, Tuning};
use crate::{guess_subnet, Config, Engine, Fleet};

type Shared = Arc<Engine>;

pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        let msg = e.to_string();
        let code = if msg == "login required" { StatusCode::UNAUTHORIZED } else { StatusCode::BAD_GATEWAY };
        ApiError(code, msg)
    }
}

type R<T> = Result<Json<T>, ApiError>;

fn bad(msg: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg.into())
}

fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "no such miner".into())
}

#[derive(Serialize)]
pub struct MinerView {
    #[serde(flatten)]
    pub row: MinerRow,
    pub online: bool,
    pub last_seen: i64,
    pub error: String,
    pub needs_login: bool,
    pub snap: Option<Snapshot>,
    /// watts at the outlet from a linked smart plug
    pub wall: Option<f64>,
}

fn view(e: &Engine, row: MinerRow) -> MinerView {
    let l = e.live_of(row.id);
    MinerView {
        online: l.online,
        last_seen: l.last_seen,
        needs_login: l.error == "login required",
        error: l.error,
        snap: l.snap,
        wall: l.wall,
        row,
    }
}

fn miner(e: &Engine, id: i64) -> Result<MinerRow, ApiError> {
    e.db.miner(id).map_err(ApiError::from)?.ok_or_else(not_found)
}

pub fn router(engine: Shared, cfg: &Config) -> Router {
    let engine_for_metrics = engine.clone();
    let api = Router::new()
        .route("/health", get(|| async { Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})) }))
        .route("/overview", get(overview))
        .route("/miners", get(list).post(add))
        .route("/miners/{id}", get(one).patch(rename).delete(remove))
        .route("/miners/{id}/history", get(miner_history))
        .route("/miners/{id}/pools", get(get_pools).put(put_pools))
        .route("/miners/{id}/tuning", get(get_tuning).put(put_tuning))
        .route("/miners/{id}/restart", post(restart))
        .route("/miners/{id}/retune", post(retune))
        .route("/miners/{id}/login", post(login))
        .route("/miners/{id}/swarm", get(swarm))
        .route("/pools/apply", post(apply_pools))
        .route("/bulk/restart", post(bulk_restart))
        .route("/fleet/health", get(fleet_health))
        .route("/firmware", get(firmware))
        .route("/report", get(report))
        .route("/report.csv", get(report_csv))
        .route("/history.csv", get(history_csv))
        .route("/groups", get(groups))
        .route("/plugs", get(list_plugs).post(add_plug))
        .route("/plugs/{id}", axum::routing::patch(link_plug).delete(remove_plug))
        .route("/plugs/matter", get(matter_nodes))
        .route("/plugs/matter/pair", post(matter_pair))
        .route("/miners/{id}/backups", get(list_backups).post(make_backup))
        .route("/backups/{id}", get(get_backup))
        .route("/backups/{id}/restore", post(restore_backup))
        .route("/automation", get(automation))
        .route("/alerts/test", post(alerts_test))
        .route("/alerts/kinds", get(alert_kinds))
        .route("/login", post(login_web))
        .route("/logout", post(logout_web))
        .route("/session", get(session))
        .route("/stats/luck", get(stats_luck))
        .route("/earnings", get(earnings))
        .route("/earnings.csv", get(earnings_csv))
        .route("/world", get(world))
        .route("/world/join", post(world_join))
        .route("/world/leave", post(world_leave))
        .route("/ha", get(ha_status))
        .route("/firmware/update", post(firmware_update))
        .route("/firmware/progress", get(firmware_progress))
        .route("/miners/{id}/tune", post(tune_start))
        .route("/tuner", get(tuner_status))
        .route("/tuner/stop", post(tuner_stop))
        .route("/tuner/apply", post(tuner_apply))
        .route("/password", post(set_password))
        .route("/metrics", get(metrics))
        .route("/history", get(fleet_history))
        .route("/market", get(market))
        .route("/leaderboard", get(leaderboard))
        .route("/events", get(events))
        .route("/scan", get(scan_info).post(scan))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/pool", get(pool_status))
        .route("/pool/history", get(pool_history))
        .route("/pool/point/{id}", post(pool_point))
        .route("/export", get(export))
        .route("/import", post(import))
        .layer(middleware::from_fn_with_state(engine.clone(), auth))
        .with_state(engine);

    let mut app = Router::new()
        .route("/metrics", get(metrics))
        .layer(middleware::from_fn_with_state(engine_for_metrics.clone(), auth))
        .with_state(engine_for_metrics)
        .nest("/api", api);
    if let Some(dir) = &cfg.static_dir {
        let index = dir.join("index.html");
        app = app.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)));
    }
    if !cfg.cors_origins.is_empty() {
        let origins: Vec<HeaderValue> = cfg.cors_origins.iter().filter_map(|o| o.parse().ok()).collect();
        app = app.layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(origins))
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE])
                .allow_headers([header::CONTENT_TYPE, "x-axe-token".parse().unwrap()]),
        );
    }
    app
}

async fn auth(State(e): State<Shared>, req: Request, next: Next) -> Response {
    if let Some(tok) = &e.token {
        let ok = req
            .headers()
            .get("x-axe-token")
            .and_then(|v| v.to_str().ok())
            .map(|v| v == tok)
            .unwrap_or(false);
        if !ok {
            return ApiError(StatusCode::UNAUTHORIZED, "missing app token".into()).into_response();
        }
        return next.run(req).await;
    }
    // optional web UI password
    if !e.setting("web_pass").is_empty() {
        let path = req.uri().path().to_string();
        let open = ["/login", "/logout", "/session", "/health"].iter().any(|p| path.ends_with(p));
        if !open && !logged_in(&e, &req) {
            return ApiError(StatusCode::UNAUTHORIZED, "login required".into()).into_response();
        }
    }
    next.run(req).await
}

fn logged_in(e: &Engine, req: &Request) -> bool {
    req.headers()
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(crate::auth::cookie)
        .is_some_and(|c| e.sessions.read().unwrap().contains(&c))
}

// ---------- overview & miners

#[derive(Serialize)]
struct Overview {
    fleet: Fleet,
    miners: Vec<MinerView>,
    events: Vec<Event>,
}

async fn overview(State(e): State<Shared>) -> R<Overview> {
    let miners = e.db.miners()?.into_iter().map(|m| view(&e, m)).collect();
    Ok(Json(Overview { fleet: e.fleet(), miners, events: e.db.events(None, 12)? }))
}

async fn list(State(e): State<Shared>) -> R<Vec<MinerView>> {
    Ok(Json(e.db.miners()?.into_iter().map(|m| view(&e, m)).collect()))
}

async fn one(State(e): State<Shared>, Path(id): Path<i64>) -> R<MinerView> {
    let m = miner(&e, id)?;
    Ok(Json(view(&e, m)))
}

#[derive(Deserialize)]
struct AddBody {
    ip: String,
    #[serde(default)]
    name: String,
}

fn clean_ip(ip: &str) -> String {
    ip.trim().trim_start_matches("http://").trim_start_matches("https://").trim_end_matches('/').to_string()
}

async fn add(State(e): State<Shared>, Json(b): Json<AddBody>) -> R<MinerView> {
    let ip = clean_ip(&b.ip);
    if ip.is_empty() {
        return Err(bad("enter an IP address or hostname"));
    }
    if e.db.miner_by_ip(&ip)?.is_some() {
        return Err(bad("that miner is already in the list"));
    }
    let found = e
        .client
        .detect_slow(&ip)
        .await
        .ok_or_else(|| ApiError(StatusCode::BAD_GATEWAY, format!("no AxeForge or AxeOS miner answered at {ip}")))?;
    let name = if b.name.trim().is_empty() {
        if found.hostname.is_empty() { found.model.clone() } else { found.hostname.clone() }
    } else {
        b.name.trim().to_string()
    };
    let id = e.db.add_miner(&ip, &name, &found.kind, &found.model)?;
    e.db.add_event(Some(id), "added", &format!("Added {name} ({}) at {ip}", found.model))?;
    e.poll_once().await;
    let m = miner(&e, id)?;
    Ok(Json(view(&e, m)))
}

#[derive(Deserialize)]
struct RenameBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    group: Option<String>,
}

async fn rename(State(e): State<Shared>, Path(id): Path<i64>, Json(b): Json<RenameBody>) -> R<MinerView> {
    miner(&e, id)?;
    if let Some(n) = b.name {
        e.db.rename_miner(id, n.trim())?;
    }
    if let Some(g) = b.group {
        e.db.set_group(id, g.trim())?;
    }
    let m = miner(&e, id)?;
    Ok(Json(view(&e, m)))
}

async fn remove(State(e): State<Shared>, Path(id): Path<i64>) -> R<Value> {
    miner(&e, id)?;
    e.db.delete_miner(id)?;
    e.live.write().unwrap().remove(&id);
    Ok(Json(json!({"ok": true})))
}

// ---------- history & events

#[derive(Deserialize)]
struct RangeQ {
    #[serde(default)]
    range: String,
}

fn range(r: &str) -> (i64, i64) {
    match r {
        "6h" => (6 * 3600, 120),
        "24h" => (86_400, 600),
        "7d" => (7 * 86_400, 3600),
        "30d" => (30 * 86_400, 6 * 3600),
        _ => (3600, 30),
    }
}

async fn miner_history(State(e): State<Shared>, Path(id): Path<i64>, Query(q): Query<RangeQ>) -> R<Vec<db::Point>> {
    miner(&e, id)?;
    let (span, bucket) = range(&q.range);
    Ok(Json(e.db.history(Some(id), db::now() - span, bucket)?))
}

async fn fleet_history(State(e): State<Shared>, Query(q): Query<RangeQ>) -> R<Vec<db::Point>> {
    let (span, bucket) = range(&q.range);
    Ok(Json(e.db.history(None, db::now() - span, bucket)?))
}

#[derive(Deserialize)]
struct EventsQ {
    miner: Option<i64>,
    limit: Option<i64>,
}

async fn events(State(e): State<Shared>, Query(q): Query<EventsQ>) -> R<Vec<Event>> {
    Ok(Json(e.db.events(q.miner, q.limit.unwrap_or(100).clamp(1, 1000))?))
}

// ---------- pools, tuning, control

async fn get_pools(State(e): State<Shared>, Path(id): Path<i64>) -> R<PoolConfig> {
    let m = miner(&e, id)?;
    Ok(Json(e.client.pools(&m.ip, &m.kind, &m.session).await?))
}

async fn put_pools(State(e): State<Shared>, Path(id): Path<i64>, Json(cfg): Json<PoolConfig>) -> R<Value> {
    let m = miner(&e, id)?;
    let msg = e.client.set_pools(&m.ip, &m.kind, &m.session, &cfg).await?;
    e.db.add_event(Some(id), "config", &format!("Pools changed on {}", display(&m)))?;
    Ok(Json(json!({"ok": true, "message": msg})))
}

#[derive(Deserialize)]
struct ApplyBody {
    miners: Vec<i64>,
    pools: PoolConfig,
}

/// Copies one pool setup onto several miners. Fails per miner, not as a whole.
async fn apply_pools(State(e): State<Shared>, Json(b): Json<ApplyBody>) -> R<Value> {
    let mut results = vec![];
    for id in b.miners {
        let Ok(Some(m)) = e.db.miner(id) else { continue };
        let r = e.client.set_pools(&m.ip, &m.kind, &m.session, &b.pools).await;
        if r.is_ok() {
            let _ = e.db.add_event(Some(id), "config", &format!("Pools changed on {}", display(&m)));
        }
        results.push(json!({"id": id, "ok": r.is_ok(), "message": r.unwrap_or_else(|x| x.to_string())}));
    }
    Ok(Json(json!({"results": results})))
}

async fn get_tuning(State(e): State<Shared>, Path(id): Path<i64>) -> R<Tuning> {
    let m = miner(&e, id)?;
    Ok(Json(e.client.tuning(&m.ip, &m.kind, &m.session).await?))
}

async fn put_tuning(State(e): State<Shared>, Path(id): Path<i64>, Json(t): Json<Tuning>) -> R<Value> {
    let m = miner(&e, id)?;
    if let Some(l) = e.client.tuning(&m.ip, &m.kind, &m.session).await?.limits {
        if let (Some(f), Some(max)) = (t.freq, l.max_freq) {
            if f > max {
                return Err(bad(&format!("{f} MHz is above this board's limit of {max} MHz")));
            }
        }
        if let (Some(v), Some(lo), Some(hi)) = (t.core_mv, l.min_mv, l.max_mv) {
            if v < lo || v > hi {
                return Err(bad(&format!("core voltage must be between {lo} and {hi} mV")));
            }
        }
    }
    let msg = e.client.set_tuning(&m.ip, &m.kind, &m.session, &t).await?;
    e.db.add_event(Some(id), "config", &format!("Tuning changed on {}", display(&m)))?;
    Ok(Json(json!({"ok": true, "message": msg})))
}

async fn restart(State(e): State<Shared>, Path(id): Path<i64>) -> R<Value> {
    let m = miner(&e, id)?;
    let msg = e.restart(&m).await?;
    e.db.add_event(Some(id), "restart", &format!("Restart sent to {}", display(&m)))?;
    Ok(Json(json!({"ok": true, "message": if msg.trim().is_empty() { "Restarting".to_string() } else { msg }})))
}

async fn retune(State(e): State<Shared>, Path(id): Path<i64>) -> R<Value> {
    let m = miner(&e, id)?;
    let msg = e.client.retune(&m.ip, &m.kind, &m.session).await?;
    e.db.add_event(Some(id), "config", &format!("Auto-tune restarted on {}", display(&m)))?;
    Ok(Json(json!({"ok": true, "message": if msg.trim().is_empty() { "Auto-tune restarted".to_string() } else { msg }})))
}

#[derive(Deserialize)]
struct LoginBody {
    code: String,
}

async fn login(State(e): State<Shared>, Path(id): Path<i64>, Json(b): Json<LoginBody>) -> R<Value> {
    let m = miner(&e, id)?;
    let token = e.client.login(&m.ip, b.code.trim()).await?;
    e.db.set_session(id, &token)?;
    e.wake.notify_one();
    Ok(Json(json!({"ok": true})))
}

async fn swarm(State(e): State<Shared>, Path(id): Path<i64>) -> R<Value> {
    let m = miner(&e, id)?;
    let peers = e.client.swarm(&m.ip, &m.session).await?;
    let known: Vec<String> = e.db.miners()?.into_iter().map(|m| m.ip).collect();
    let out: Vec<Value> = peers
        .into_iter()
        .map(|p| json!({"ip": p.ip, "name": p.name, "model": p.model, "known": known.contains(&p.ip)}))
        .collect();
    Ok(Json(json!({ "peers": out })))
}

fn display(m: &MinerRow) -> String {
    if m.name.is_empty() { m.ip.clone() } else { m.name.clone() }
}

#[derive(Deserialize)]
struct BulkBody {
    miners: Vec<i64>,
}

/// Restarts several miners. Fails per miner, not as a whole.
async fn bulk_restart(State(e): State<Shared>, Json(b): Json<BulkBody>) -> R<Value> {
    let mut results = vec![];
    for id in b.miners {
        let Ok(Some(m)) = e.db.miner(id) else { continue };
        let r = e.restart(&m).await;
        if r.is_ok() {
            let _ = e.db.add_event(Some(id), "restart", &format!("Restart sent to {}", display(&m)));
        }
        results.push(json!({"id": id, "ok": r.is_ok(), "message": r.map(|_| "Restarting".to_string()).unwrap_or_else(|x| x.to_string())}));
    }
    Ok(Json(json!({"results": results})))
}

// ---------- health, firmware, reports

async fn fleet_health(State(e): State<Shared>) -> R<Vec<crate::MinerHealth>> {
    Ok(Json(e.health()))
}

async fn firmware(State(e): State<Shared>) -> R<Value> {
    let fw = e.firmware.read().unwrap();
    let list: Vec<_> = crate::firmware::REPOS.iter().filter_map(|r| fw.get(r).cloned()).collect();
    let app = crate::firmware::app_update(fw.get(crate::firmware::APP_REPO));
    Ok(Json(json!({"enabled": e.setting("fw_check") != "0", "releases": list, "app": app, "version": env!("CARGO_PKG_VERSION")})))
}

#[derive(Deserialize)]
struct ReportQ {
    #[serde(default)]
    days: Option<i64>,
    /// minutes east of UTC, like -new Date().getTimezoneOffset()
    #[serde(default)]
    tz: Option<i64>,
    #[serde(default)]
    miner: Option<i64>,
    #[serde(default)]
    range: String,
}

async fn report(State(e): State<Shared>, Query(q): Query<ReportQ>) -> R<crate::report::Report> {
    let off = q.tz.unwrap_or(0).clamp(-14 * 60, 14 * 60) * 60;
    Ok(Json(crate::report::build(&e, q.days.unwrap_or(7), off, q.miner)?))
}

fn csv_response(name: &str, body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        body,
    )
        .into_response()
}

async fn report_csv(State(e): State<Shared>, Query(q): Query<ReportQ>) -> Result<Response, ApiError> {
    let off = q.tz.unwrap_or(0).clamp(-14 * 60, 14 * 60) * 60;
    let r = crate::report::build(&e, q.days.unwrap_or(30), off, q.miner)?;
    Ok(csv_response(&format!("axemobile-report-{}d.csv", r.span), crate::report::csv(&r, &e, off, q.miner)?))
}

async fn history_csv(State(e): State<Shared>, Query(q): Query<ReportQ>) -> Result<Response, ApiError> {
    let span = if q.range.is_empty() { db::RAW_KEEP_SECS } else { range(&q.range).0.min(db::RAW_KEEP_SECS) };
    Ok(csv_response("axemobile-history.csv", e.db.history_csv(q.miner, db::now() - span)?))
}

// ---------- smart plugs

async fn list_plugs(State(e): State<Shared>) -> R<Value> {
    let live = e.plug_live.read().unwrap().clone();
    let list: Vec<Value> = e
        .db
        .plugs()?
        .into_iter()
        .map(|p| {
            let l = live.get(&p.id).cloned().unwrap_or_default();
            let mut v = serde_json::to_value(&p).unwrap_or(Value::Null);
            v["live"] = json!(l);
            v["pass_set"] = json!(!p.pass.is_empty());
            v
        })
        .collect();
    Ok(Json(json!({"plugs": list, "matter_url": e.setting("matter_url")})))
}

#[derive(Deserialize)]
struct PlugBody {
    kind: String,
    #[serde(default)]
    name: String,
    /// Tapo: the plug's IP. Matter: the server URL (the setting when empty).
    #[serde(default)]
    address: String,
    #[serde(default)]
    node: i64,
    #[serde(default)]
    endpoint: Option<i64>,
    #[serde(default)]
    user: String,
    #[serde(default)]
    pass: String,
    #[serde(default)]
    miner_id: Option<i64>,
}

/// Adds a plug after one good reading, so a typo shows up at once.
async fn add_plug(State(e): State<Shared>, Json(b): Json<PlugBody>) -> R<Value> {
    let mut p = db::Plug { name: b.name.trim().chars().take(40).collect(), kind: b.kind.clone(), miner_id: b.miner_id, ..Default::default() };
    match b.kind.as_str() {
        crate::plugs::MATTER => {
            p.address = if b.address.trim().is_empty() { e.setting("matter_url") } else { b.address.trim().to_string() };
            if b.node <= 0 {
                return Err(bad("pick the plug's Matter node"));
            }
            p.node = b.node;
            p.endpoint = b.endpoint.unwrap_or(1);
        }
        crate::plugs::TAPO => {
            p.address = clean_ip(&b.address);
            if p.address.is_empty() || b.user.trim().is_empty() || b.pass.is_empty() {
                return Err(bad("a Tapo plug needs its IP address and your Tapo email and password"));
            }
            p.user = b.user.trim().to_string();
            p.pass = b.pass.clone();
        }
        _ => return Err(bad("the plug type should be matter or tapo")),
    }
    let reading = crate::plugs::read(&e.tapo, &p).await.map_err(|x| ApiError(StatusCode::BAD_GATEWAY, x.to_string()))?;
    let id = e.db.add_plug(&p)?;
    if let Some(m) = p.miner_id {
        e.db.link_plug(id, Some(m), None)?;
    }
    e.wake.notify_one();
    Ok(Json(json!({"ok": true, "id": id, "reading": reading})))
}

#[derive(Deserialize)]
struct LinkBody {
    #[serde(default)]
    miner_id: Option<i64>,
    #[serde(default)]
    name: Option<String>,
}

async fn link_plug(State(e): State<Shared>, Path(id): Path<i64>, Json(b): Json<LinkBody>) -> R<Value> {
    if let Some(m) = b.miner_id {
        miner(&e, m)?;
    }
    e.db.link_plug(id, b.miner_id, b.name.as_deref().map(str::trim))?;
    e.wake.notify_one();
    Ok(Json(json!({"ok": true})))
}

async fn remove_plug(State(e): State<Shared>, Path(id): Path<i64>) -> R<Value> {
    e.db.delete_plug(id)?;
    e.plug_live.write().unwrap().remove(&id);
    e.tapo.lock().await.remove(&id);
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct ServerQ {
    #[serde(default)]
    server: String,
}

fn server_url(e: &Engine, s: &str) -> String {
    if s.trim().is_empty() { e.setting("matter_url") } else { s.trim().to_string() }
}

/// Plugs on the Matter Server that measure power.
async fn matter_nodes(State(e): State<Shared>, Query(q): Query<ServerQ>) -> R<Value> {
    let url = server_url(&e, &q.server);
    let list = crate::plugs::matter_list(&url).await.map_err(|x| ApiError(StatusCode::BAD_GATEWAY, x.to_string()))?;
    if !q.server.trim().is_empty() {
        let _ = e.db.set_setting("matter_url", &url);
    }
    Ok(Json(json!(list.into_iter().map(|(n, ep, label)| json!({"node": n, "endpoint": ep, "label": label})).collect::<Vec<_>>())))
}

#[derive(Deserialize)]
struct PairBody {
    #[serde(default)]
    server: String,
    code: String,
}

async fn matter_pair(State(e): State<Shared>, Json(b): Json<PairBody>) -> R<Value> {
    let url = server_url(&e, &b.server);
    let node = crate::plugs::matter_pair(&url, &b.code).await.map_err(|x| ApiError(StatusCode::BAD_GATEWAY, x.to_string()))?;
    Ok(Json(json!({"ok": true, "node": node})))
}

// ---------- groups, backups

async fn groups(State(e): State<Shared>) -> R<Vec<String>> {
    Ok(Json(e.db.groups()?))
}

async fn list_backups(State(e): State<Shared>, Path(id): Path<i64>) -> R<Vec<db::Backup>> {
    miner(&e, id)?;
    Ok(Json(e.db.backups(id)?))
}

#[derive(Deserialize, Default)]
struct NoteBody {
    #[serde(default)]
    note: String,
}

async fn make_backup(State(e): State<Shared>, Path(id): Path<i64>, Json(b): Json<NoteBody>) -> R<Value> {
    let m = miner(&e, id)?;
    let bid = crate::backup::take(&e, &m, if b.note.trim().is_empty() { "manual" } else { b.note.trim() }).await?;
    Ok(Json(json!({"ok": true, "id": bid})))
}

async fn get_backup(State(e): State<Shared>, Path(id): Path<i64>) -> R<Value> {
    let b = e.db.backup(id)?.ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such backup".into()))?;
    let data: Value = serde_json::from_str(&b.data).unwrap_or(Value::Null);
    Ok(Json(json!({"id": b.id, "miner_id": b.miner_id, "ts": b.ts, "note": b.note, "data": data})))
}

#[derive(Deserialize)]
struct RestoreBody {
    /// the miner to write it to; the backup's own miner when left out
    #[serde(default)]
    miners: Vec<i64>,
    #[serde(default = "yes")]
    pools: bool,
    #[serde(default = "yes")]
    tuning: bool,
}

fn yes() -> bool {
    true
}

async fn restore_backup(State(e): State<Shared>, Path(id): Path<i64>, Json(b): Json<RestoreBody>) -> R<Value> {
    let bk = e.db.backup(id)?.ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such backup".into()))?;
    let targets = if b.miners.is_empty() { vec![bk.miner_id] } else { b.miners };
    let what = crate::backup::What { pools: b.pools, tuning: b.tuning };
    let mut results = vec![];
    for t in targets {
        let Ok(Some(m)) = e.db.miner(t) else { continue };
        let r = crate::backup::restore(&e, id, &m, what).await;
        results.push(json!({"id": t, "ok": r.is_ok(), "message": r.unwrap_or_else(|x| x.to_string())}));
    }
    Ok(Json(json!({"results": results})))
}

// ---------- automation, alerts

async fn automation(State(e): State<Shared>) -> R<Value> {
    Ok(Json(crate::automation::status(&e)))
}

async fn alert_kinds() -> R<Value> {
    Ok(Json(json!(crate::alerts::KINDS.iter().map(|(k, l)| json!({"kind": k, "label": l})).collect::<Vec<_>>())))
}

async fn alerts_test(State(e): State<Shared>) -> R<Value> {
    let ch = crate::alerts::Channels::from(&e);
    if !ch.any() {
        return Err(bad("set up Telegram, Discord or ntfy first"));
    }
    let errs = crate::alerts::send(&e, &ch, "✅ AxeMobile test", &crate::alerts::summary_text(&e), false).await;
    if errs.is_empty() {
        Ok(Json(json!({"ok": true})))
    } else {
        Err(ApiError(StatusCode::BAD_GATEWAY, errs.join("; ")))
    }
}

// ---------- web login

#[derive(Deserialize)]
struct WebLoginBody {
    password: String,
}

fn session_cookie(value: &str, max_age: i64) -> String {
    format!("{}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}", crate::auth::COOKIE)
}

async fn login_web(State(e): State<Shared>, Json(b): Json<WebLoginBody>) -> Result<Response, ApiError> {
    let stored = e.setting("web_pass");
    if stored.is_empty() {
        return Ok(Json(json!({"ok": true})).into_response());
    }
    if !crate::auth::verify(&stored, &b.password) {
        // slow down guessing a little
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        return Err(ApiError(StatusCode::UNAUTHORIZED, "wrong password".into()));
    }
    let s = crate::auth::new_session();
    e.sessions.write().unwrap().insert(s.clone());
    Ok(([(header::SET_COOKIE, session_cookie(&s, 30 * 86_400))], Json(json!({"ok": true}))).into_response())
}

async fn logout_web(State(e): State<Shared>, req: Request) -> Response {
    if let Some(c) = req.headers().get(header::COOKIE).and_then(|v| v.to_str().ok()).and_then(crate::auth::cookie) {
        e.sessions.write().unwrap().remove(&c);
    }
    ([(header::SET_COOKIE, session_cookie("", 0))], Json(json!({"ok": true}))).into_response()
}

async fn session(State(e): State<Shared>, req: Request) -> Json<Value> {
    let required = e.token.is_none() && !e.setting("web_pass").is_empty();
    Json(json!({"required": required, "ok": !required || logged_in(&e, &req)}))
}

#[derive(Deserialize)]
struct PasswordBody {
    #[serde(default)]
    password: String,
}

/// Sets, changes or (with an empty password) removes the web UI password.
/// Reaching this route already needs a session when one is set.
async fn set_password(State(e): State<Shared>, Json(b): Json<PasswordBody>) -> Result<Response, ApiError> {
    if b.password.is_empty() {
        e.db.set_setting("web_pass", "")?;
        e.sessions.write().unwrap().clear();
        return Ok(Json(json!({"ok": true, "required": false})).into_response());
    }
    if b.password.chars().count() < 8 {
        return Err(bad("use at least 8 characters"));
    }
    e.db.set_setting("web_pass", &crate::auth::hash(&b.password))?;
    // everyone else logs in again; this browser stays in
    let s = crate::auth::new_session();
    {
        let mut ss = e.sessions.write().unwrap();
        ss.clear();
        ss.insert(s.clone());
    }
    Ok(([(header::SET_COOKIE, session_cookie(&s, 30 * 86_400))], Json(json!({"ok": true, "required": true}))).into_response())
}

// ---------- Home Assistant, firmware updates, tuner

async fn ha_status(State(e): State<Shared>) -> R<crate::ha::Status> {
    Ok(Json(e.ha.read().unwrap().clone()))
}

async fn firmware_update(State(e): State<Shared>, Json(b): Json<BulkBody>) -> R<Value> {
    if b.miners.is_empty() {
        return Err(bad("pick at least one miner"));
    }
    crate::ota::start_many(&e, b.miners).await.map_err(|x| bad(&x.to_string()))?;
    Ok(Json(json!({"ok": true})))
}

async fn firmware_progress(State(e): State<Shared>) -> R<Value> {
    Ok(Json(json!(e.ota.read().unwrap().clone())))
}

#[derive(Deserialize, Default)]
struct TuneBody {
    #[serde(default)]
    quick: bool,
}

async fn tune_start(State(e): State<Shared>, Path(id): Path<i64>, Json(b): Json<TuneBody>) -> R<Value> {
    let m = miner(&e, id)?;
    crate::tuner::start(&e, &m, b.quick).await.map_err(|x| bad(&x.to_string()))?;
    Ok(Json(json!({"ok": true})))
}

async fn tuner_status(State(e): State<Shared>) -> R<Value> {
    Ok(Json(json!(e.tuner.read().unwrap().clone())))
}

async fn tuner_stop(State(e): State<Shared>) -> R<Value> {
    crate::tuner::stop(&e);
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct ApplyStep {
    step: usize,
}

async fn tuner_apply(State(e): State<Shared>, Json(b): Json<ApplyStep>) -> R<Value> {
    let msg = crate::tuner::apply(&e, b.step).await.map_err(|x| bad(&x.to_string()))?;
    Ok(Json(json!({"ok": true, "message": msg})))
}

// ---------- luck and earnings

#[derive(Deserialize)]
struct DaysQ {
    #[serde(default)]
    days: Option<i64>,
}

async fn stats_luck(State(e): State<Shared>, Query(q): Query<DaysQ>) -> R<Value> {
    Ok(Json(crate::stats::luck(&e, q.days.unwrap_or(30).clamp(1, 400))?))
}

async fn earnings(State(e): State<Shared>, Query(q): Query<DaysQ>) -> R<Value> {
    Ok(Json(crate::stats::earnings(&e, q.days.unwrap_or(30).clamp(1, 400))?))
}

async fn earnings_csv(State(e): State<Shared>, Query(q): Query<DaysQ>) -> Result<Response, ApiError> {
    let days = q.days.unwrap_or(365).clamp(1, 400);
    Ok(csv_response(&format!("axemobile-earnings-{days}d.csv"), crate::stats::earnings_csv(&e, days)?))
}

// ---------- shared leaderboard

#[derive(Deserialize)]
struct WorldQ {
    #[serde(default)]
    board: String,
}

async fn world(State(e): State<Shared>, Query(q): Query<WorldQ>) -> R<Value> {
    let board = if q.board.is_empty() { "verified" } else { q.board.as_str() };
    let mut v = crate::leaderboard::top(&e, board).await?;
    v["joined"] = json!(e.setting("lb_enabled") == "1");
    v["my_id"] = json!(e.setting("lb_id"));
    Ok(Json(v))
}

#[derive(Deserialize)]
struct JoinBody {
    name: String,
    #[serde(default)]
    country: String,
}

async fn world_join(State(e): State<Shared>, Json(b): Json<JoinBody>) -> R<Value> {
    let name: String = b.name.trim().chars().take(24).collect();
    if name.is_empty() {
        return Err(bad("pick a name to show on the leaderboard"));
    }
    e.db.set_setting("lb_name", &name)?;
    e.db.set_setting("lb_country", &b.country.trim().chars().take(2).collect::<String>().to_uppercase())?;
    crate::leaderboard::join(&e).await?;
    Ok(Json(json!({"ok": true})))
}

async fn world_leave(State(e): State<Shared>) -> R<Value> {
    crate::leaderboard::leave(&e).await?;
    Ok(Json(json!({"ok": true})))
}

// ---------- Prometheus

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ")
}

async fn metrics(State(e): State<Shared>) -> Result<Response, ApiError> {
    if e.setting("metrics") == "0" {
        return Err(ApiError(StatusCode::NOT_FOUND, "metrics are off".into()));
    }
    let mut out = String::new();
    let mut gauge = |name: &str, help: &str, rows: Vec<(String, f64)>| {
        out.push_str(&format!("# HELP axemobile_{name} {help}\n# TYPE axemobile_{name} gauge\n"));
        for (labels, v) in rows {
            if v.is_finite() {
                out.push_str(&format!("axemobile_{name}{labels} {v}\n"));
            }
        }
    };
    let miners = e.db.miners()?;
    let health: std::collections::HashMap<i64, crate::MinerHealth> = e.health().into_iter().map(|h| (h.id, h)).collect();
    let lab = |m: &MinerRow| format!("{{miner=\"{}\",ip=\"{}\",model=\"{}\",group=\"{}\"}}", esc(&display(m)), esc(&m.ip), esc(&m.model), esc(&m.grp));
    let rows = |f: &dyn Fn(&crate::Live) -> Option<f64>| -> Vec<(String, f64)> {
        miners.iter().filter_map(|m| f(&e.live_of(m.id)).map(|v| (lab(m), v))).collect()
    };
    gauge("up", "1 when the miner answered the last read", rows(&|l| Some(if l.online { 1.0 } else { 0.0 })));
    gauge("hashrate_ghs", "Hashrate in GH/s", rows(&|l| l.snap.as_ref().filter(|_| l.online).and_then(|s| s.hashrate)));
    gauge("expected_hashrate_ghs", "Expected hashrate in GH/s", rows(&|l| l.snap.as_ref().and_then(|s| s.expected)));
    gauge("chip_temp_celsius", "ASIC temperature", rows(&|l| l.snap.as_ref().filter(|_| l.online).and_then(|s| s.temp)));
    gauge("vr_temp_celsius", "Voltage regulator temperature", rows(&|l| l.snap.as_ref().filter(|_| l.online).and_then(|s| s.vr_temp)));
    gauge("power_watts", "Power draw the miner reports", rows(&|l| l.snap.as_ref().filter(|_| l.online).and_then(|s| s.power)));
    gauge("wall_watts", "Power at the outlet, from a linked smart plug", rows(&|l| l.wall));
    gauge("input_volts", "Input voltage", rows(&|l| l.snap.as_ref().filter(|_| l.online).and_then(|s| s.vin)));
    gauge("frequency_mhz", "ASIC clock", rows(&|l| l.snap.as_ref().and_then(|s| s.freq)));
    gauge("core_millivolts", "ASIC core voltage", rows(&|l| l.snap.as_ref().and_then(|s| s.core_mv)));
    gauge("fan_rpm", "Fan speed", rows(&|l| l.snap.as_ref().filter(|_| l.online).and_then(|s| s.fan_rpm)));
    gauge("fan_percent", "Fan duty", rows(&|l| l.snap.as_ref().and_then(|s| s.fan_pct)));
    gauge("wifi_rssi_dbm", "Wi-Fi signal", rows(&|l| l.snap.as_ref().and_then(|s| s.rssi)));
    gauge("uptime_seconds", "Seconds since the miner booted", rows(&|l| l.snap.as_ref().filter(|_| l.online).and_then(|s| s.uptime)));
    gauge("shares_accepted", "Accepted shares since boot", rows(&|l| l.snap.as_ref().and_then(|s| s.accepted)));
    gauge("shares_rejected", "Rejected shares since boot", rows(&|l| l.snap.as_ref().and_then(|s| s.rejected)));
    gauge("best_difficulty", "Best share difficulty ever", miners.iter().map(|m| (lab(m), m.best_diff)).collect());
    gauge("health_score", "AxeMobile health score, 0 to 100", miners.iter().filter_map(|m| health.get(&m.id).map(|h| (lab(m), h.report.score as f64))).collect());
    gauge("availability_24h", "Share of reads answered in the last 24 hours", miners.iter().filter_map(|m| health.get(&m.id).and_then(|h| h.availability_24h).map(|a| (lab(m), a))).collect());
    let f = e.fleet();
    gauge("fleet_hashrate_ghs", "Total hashrate of the fleet", vec![(String::new(), f.hashrate)]);
    gauge("fleet_power_watts", "Total power of the fleet", vec![(String::new(), f.power)]);
    gauge("fleet_online", "Miners answering", vec![(String::new(), f.online as f64)]);
    gauge("fleet_miners", "Miners in AxeMobile", vec![(String::new(), f.total as f64)]);
    if let Some(p) = e.price.read().unwrap().as_ref() {
        gauge("electricity_price_kwh", "Current electricity price per kWh", vec![(String::new(), p.value)]);
    }
    Ok(([(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")], out).into_response())
}

// ---------- scan

async fn scan_info(State(e): State<Shared>) -> R<Value> {
    let saved = e.setting("scan_subnet");
    Ok(Json(json!({ "subnet": if saved.is_empty() { guess_subnet() } else { saved } })))
}

#[derive(Deserialize)]
struct ScanBody {
    #[serde(default)]
    subnet: String,
}

async fn scan(State(e): State<Shared>, Json(b): Json<ScanBody>) -> R<Value> {
    let subnet = if b.subnet.trim().is_empty() { guess_subnet() } else { b.subnet.trim().to_string() };
    let base = crate::subnet_base(&subnet).ok_or_else(|| bad("subnet should look like 192.168.1"))?;
    let _ = e.db.set_setting("scan_subnet", &base);
    let found = e.scan(&base).await;
    let known: Vec<String> = e.db.miners()?.into_iter().map(|m| m.ip).collect();
    let out: Vec<Value> = found
        .into_iter()
        .map(|f| {
            let k = known.contains(&f.ip);
            let mut v = serde_json::to_value(f).unwrap_or(Value::Null);
            v["known"] = json!(k);
            v
        })
        .collect();
    Ok(Json(json!({"subnet": base, "found": out})))
}

// ---------- settings, backup

async fn get_settings(State(e): State<Shared>) -> R<Value> {
    let (samples, hourly, events) = e.db.stats()?;
    Ok(Json(json!({
        "settings": public_settings(&e),
        "fixed": e.fixed.read().unwrap().keys().cloned().collect::<Vec<_>>(),
        "db": {"samples": samples, "hourly": hourly, "events": events},
    })))
}

async fn put_settings(State(e): State<Shared>, Json(b): Json<HashMap<String, Value>>) -> R<Value> {
    for (k, v) in b {
        if !crate::DEFAULTS.iter().any(|(d, _)| *d == k) || e.is_fixed(&k) {
            continue;
        }
        let s = match v {
            Value::String(s) => s,
            Value::Bool(x) => (if x { "1" } else { "0" }).into(),
            other => other.to_string(),
        };
        // the UI never gets secrets back: empty means "keep it", and a
        // special value clears it; the web password has its own route
        if crate::SECRETS.contains(&k.as_str()) {
            if k == "web_pass" || s.is_empty() {
                continue;
            }
            if s == "__clear__" {
                e.db.set_setting(&k, "")?;
                continue;
            }
        }
        e.db.set_setting(&k, &s)?;
    }
    e.wake.notify_one();
    e.pool_wake.notify_one();
    Ok(Json(json!({"settings": public_settings(&e)})))
}

/// Settings without secrets: the RPC password becomes `node_pass_set`.
/// Settings without secrets: each secret comes back empty, with `<key>_set`.
fn public_settings(e: &Engine) -> HashMap<String, String> {
    let mut s = e.settings();
    for k in crate::SECRETS {
        let set = s.remove(*k).is_some_and(|p| !p.is_empty());
        s.insert(k.to_string(), String::new());
        s.insert(format!("{k}_set"), if set { "1" } else { "0" }.into());
    }
    s
}

async fn export(State(e): State<Shared>) -> R<Value> {
    let miners: Vec<Value> = e
        .db
        .miners()?
        .into_iter()
        .map(|m| json!({"ip": m.ip, "name": m.name, "kind": m.kind, "model": m.model}))
        .collect();
    let mut settings = e.settings();
    settings.retain(|k, _| !crate::SECRETS.contains(&k.as_str()) && !e.is_fixed(k));
    Ok(Json(json!({"app": "axemobile", "version": 2, "miners": miners, "settings": settings})))
}

#[derive(Deserialize)]
struct ImportMiner {
    ip: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    model: String,
}

#[derive(Deserialize)]
struct ImportBody {
    #[serde(default)]
    miners: Vec<ImportMiner>,
    #[serde(default)]
    settings: HashMap<String, String>,
}

async fn import(State(e): State<Shared>, Json(b): Json<ImportBody>) -> R<Value> {
    let mut added = 0;
    for m in b.miners {
        let ip = clean_ip(&m.ip);
        if ip.is_empty() || e.db.miner_by_ip(&ip)?.is_some() {
            continue;
        }
        let (kind, model) = if m.kind == crate::miner::AXEFORGE || m.kind == crate::miner::AXEOS {
            (m.kind, m.model)
        } else {
            match e.client.detect_slow(&ip).await {
                Some(f) => (f.kind, f.model),
                None => continue,
            }
        };
        e.db.add_miner(&ip, &m.name, &kind, &model)?;
        added += 1;
    }
    for (k, v) in b.settings {
        if crate::DEFAULTS.iter().any(|(d, _)| *d == k) && !e.is_fixed(&k) && !crate::SECRETS.contains(&k.as_str()) {
            e.db.set_setting(&k, &v)?;
        }
    }
    e.wake.notify_one();
    Ok(Json(json!({"added": added})))
}

// ---------- AxePool

async fn pool_status(State(e): State<Shared>) -> R<Value> {
    let st = e.pool.status();
    let port = st.port;
    let host = crate::pool::stratum_host();
    let day = crate::pool::odds(st.hashrate, st.net_diff, 86_400.0);
    let month = crate::pool::odds(st.hashrate, st.net_diff, 30.0 * 86_400.0);
    let year = crate::pool::odds(st.hashrate, st.net_diff, 365.0 * 86_400.0);
    let expected_days = if st.hashrate > 0.0 && st.net_diff > 0.0 {
        Some(st.net_diff * 4_294_967_296.0 / (st.hashrate * 1e9) / 86_400.0)
    } else {
        None
    };
    Ok(Json(json!({
        "status": st,
        "stratum": format!("stratum+tcp://{host}:{port}"),
        "odds": {"day": day, "month": month, "year": year, "expected_days": expected_days},
        "blocks": e.db.pool_blocks(50)?,
        "bests": e.db.pool_bests()?.into_iter().map(|(w, d, ts)| json!({"worker": w, "diff": d, "ts": ts})).collect::<Vec<_>>(),
    })))
}

/// Makes AxePool the miner's first pool.
#[derive(Deserialize, Default)]
struct PointBody {
    /// the address the browser used to reach AxeMobile, when it is an IP
    #[serde(default)]
    host: Option<String>,
}

async fn pool_point(State(e): State<Shared>, Path(id): Path<i64>, Json(b): Json<PointBody>) -> R<Value> {
    let m = miner(&e, id)?;
    let msg = crate::pool::point_miner(&e, &m, b.host).await?;
    Ok(Json(json!({"ok": true, "message": msg})))
}

async fn pool_history(State(e): State<Shared>, Query(q): Query<RangeQ>) -> R<Value> {
    let (span, bucket) = range(if q.range.is_empty() { "24h" } else { &q.range });
    let pts = e.db.pool_history(db::now() - span, bucket)?;
    Ok(Json(json!(pts.into_iter().map(|(t, h)| json!({"t": t, "hashrate": h})).collect::<Vec<_>>())))
}

async fn market(State(e): State<Shared>) -> R<Value> {
    let m = e.market.read().unwrap().clone();
    Ok(Json(json!({ "market": m })))
}

async fn leaderboard(State(e): State<Shared>) -> R<Value> {
    let miners = e.db.miners()?;
    let name = |id: i64| miners.iter().find(|m| m.id == id).map(display).unwrap_or_else(|| "removed".into());
    let shares: Vec<Value> = e
        .db
        .top_shares(25)?
        .into_iter()
        .map(|(id, ts, d)| json!({"miner_id": id, "miner": name(id), "ts": ts, "diff": d}))
        .collect();
    let mut ranked: Vec<&MinerRow> = miners.iter().collect();
    ranked.sort_by(|a, b| b.best_diff.partial_cmp(&a.best_diff).unwrap_or(std::cmp::Ordering::Equal));
    let miners: Vec<Value> = ranked
        .into_iter()
        .map(|m| json!({"id": m.id, "name": display(m), "model": m.model, "best_diff": m.best_diff, "blocks": m.blocks}))
        .collect();
    Ok(Json(json!({ "shares": shares, "miners": miners })))
}

/// Read-only fleet summary for desktop widgets (the macOS WidgetKit widget
/// reads it from 127.0.0.1). No writes, no miner details beyond the basics.
pub fn widget_router(engine: Shared) -> Router {
    Router::new().route("/api/widget", get(widget)).route("/metrics", get(metrics)).with_state(engine)
}

async fn widget(State(e): State<Shared>) -> R<Value> {
    let f = e.fleet();
    let mut miners: Vec<Value> = e
        .db
        .miners()?
        .into_iter()
        .map(|m| {
            let l = e.live_of(m.id);
            let s = l.snap.as_ref();
            json!({
                "name": display(&m),
                "online": l.online,
                "hashrate": s.and_then(|s| s.hashrate),
                "temp": s.and_then(|s| s.temp),
                "power": l.power(),
            })
        })
        .collect();
    miners.sort_by(|a, b| b["hashrate"].as_f64().unwrap_or(0.0).partial_cmp(&a["hashrate"].as_f64().unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
    miners.truncate(6);
    Ok(Json(json!({
        "online": f.online,
        "total": f.total,
        "hashrate": f.hashrate,
        "power": f.power,
        "efficiency": f.efficiency,
        "best": f.best_diff,
        "hottest": f.hottest,
        "theme": e.setting("theme"),
        "miners": miners,
        "updated": db::now(),
    })))
}
