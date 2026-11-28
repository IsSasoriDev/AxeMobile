import { useEffect, useState } from "react";
import { Bell, Plus, Send, Trash2 } from "lucide-react";
import { api, type AutomationStatus, type Mode, type ScheduleWindow } from "@/api";
import { useApp } from "@/App";
import { usePoll } from "@/hooks";
import { Seg } from "@/components/bits";
import { useToast } from "@/components/Toast";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MODES: [Mode, string][] = [["eco", "Eco"], ["low", "Low power"]];
const modeLabel = (m: Mode) => (m === "full" ? "Full power" : m === "eco" ? "Eco" : "Low power");

type S = Record<string, string>;

function Switch({ title, desc, on, onChange }: { title: string; desc: string; on: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="switch">
      <div><b>{title}</b><span>{desc}</span></div>
      <input type="checkbox" className="tg" checked={on} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

export default function Automation() {
  const toast = useToast();
  const { overview } = useApp();
  const [s, setS] = useState<S | null>(null);
  const [form, setForm] = useState<S>({});
  const [kinds, setKinds] = useState<{ kind: string; label: string }[]>([]);
  const [windows, setWindows] = useState<ScheduleWindow[]>([]);
  const [groups, setGroups] = useState<string[]>([]);
  const st = usePoll(() => api<AutomationStatus>("/automation"), 20000);

  const load = async () => {
    const r = await api<{ settings: S }>("/settings");
    setS(r.settings);
    setForm(r.settings);
    try {
      setWindows(JSON.parse(r.settings.schedules || "[]"));
    } catch {
      setWindows([]);
    }
  };
  useEffect(() => {
    load().catch((e) => toast(e.message, "err"));
    api<{ kind: string; label: string }[]>("/alerts/kinds").then(setKinds).catch(() => {});
    api<string[]>("/groups").then(setGroups).catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const put = async (patch: S, msg = "Saved") => {
    try {
      const r = await api<{ settings: S }>("/settings", { method: "PUT", body: patch });
      setS(r.settings);
      // only the saved fields change, so edits in other cards stay
      setForm((f) => ({ ...f, ...Object.fromEntries(Object.keys(patch).map((k) => [k, r.settings[k] ?? ""])) }));
      if (msg) toast(msg, "ok");
      st.reload();
    } catch (e: any) {
      toast(e.message, "err");
    }
  };
  const f = (k: string) => form[k] ?? "";
  const setF = (k: string, v: string) => setForm({ ...form, [k]: v });
  const secretHint = (k: string, hint: string) => (s?.[`${k}_set`] === "1" ? "saved (leave empty to keep)" : hint);

  const saveWindows = (w: ScheduleWindow[]) => {
    setWindows(w);
    put({ schedules: JSON.stringify(w) }, "Schedule saved");
  };
  const setW = (i: number, patch: Partial<ScheduleWindow>) => setWindows(windows.map((w, j) => (j === i ? { ...w, ...patch } : w)));

  if (!s) return <div className="card empty">Loading…</div>;
  const kindsOn = (form.alert_kinds || "").split(",").filter(Boolean);
  const toggleKind = (k: string, on: boolean) => put({ alert_kinds: (on ? [...kindsOn, k] : kindsOn.filter((x) => x !== k)).join(",") }, "");
  const p = st.data?.price;
  const miners = st.data?.miners ?? [];
  const groupOpts = (
    <>
      <option value="">All miners</option>
      {groups.map((g) => <option key={g} value={g}>{g}</option>)}
    </>
  );

  return (
    <>
      <header className="top">
        <h1>Automation</h1>
        <span className="meta">Runs inside AxeMobile, once a minute, while it's open.</span>
      </header>

      {/* ---------------- auto-recovery */}
      <div className="card mb">
        <h3>Auto-recovery</h3>
        <Switch
          title="Fix stuck miners by myself"
          desc="Restarts a miner that hashes under 25% of what it should, or has no pool, for the time below. If a restart doesn't bring the pool back, it moves the miner to the backup pool."
          on={f("ar_enabled") === "1"}
          onChange={(v) => put({ ar_enabled: v ? "1" : "0" })}
        />
        <div className="row" style={{ marginTop: 6 }}>
          <div>
            <label className="f">Low hashrate for (minutes)</label>
            <input type="number" min={2} value={f("ar_low_min")} onChange={(e) => setF("ar_low_min", e.target.value)} />
          </div>
          <div>
            <label className="f">No pool for (minutes)</label>
            <input type="number" min={2} value={f("ar_nopool_min")} onChange={(e) => setF("ar_nopool_min", e.target.value)} />
          </div>
          <div>
            <label className="f">At most, per miner per day</label>
            <input type="number" min={1} max={20} value={f("ar_max_day")} onChange={(e) => setF("ar_max_day", e.target.value)} />
          </div>
        </div>
        <label className="f">Backup pool (host:port, optional)</label>
        <input value={f("ar_backup_pool")} onChange={(e) => setF("ar_backup_pool", e.target.value)} placeholder="public-pool.io:21496" />
        <div className="btns" style={{ marginTop: 12 }}>
          <button className="btn" onClick={() => put({ ar_low_min: f("ar_low_min"), ar_nopool_min: f("ar_nopool_min"), ar_max_day: f("ar_max_day"), ar_backup_pool: f("ar_backup_pool") })}>Save</button>
          <span className="meta">Each miner keeps its own username on the backup pool. Every action shows up in the activity feed.</span>
        </div>
      </div>

      {/* ---------------- schedules */}
      <div className="card mb">
        <h3>
          Power schedule
          <button className="btn alt sm" onClick={() => setWindows([...windows, { enabled: true, name: "", days: [], from: "22:00", to: "07:00", mode: "eco", group: "" }])}><Plus size={14} /> Add a time</button>
        </h3>
        <p className="meta" style={{ marginTop: 0 }}>
          Eco runs the chips at {f("eco_pct") || 75}% of their clock, low power at {f("low_pct") || 40}%. When a window ends, each miner gets its own settings back.
        </p>
        {windows.length === 0 && <div className="meta">No times set. Add one to run quieter at night, for example.</div>}
        {windows.map((w, i) => (
          <div key={i} className="pool" style={{ marginBottom: 10 }}>
            <div className="row">
              <div>
                <label className="f">Name</label>
                <input value={w.name} onChange={(e) => setW(i, { name: e.target.value })} placeholder="Night" />
              </div>
              <div>
                <label className="f">From</label>
                <input type="time" value={w.from} onChange={(e) => setW(i, { from: e.target.value })} />
              </div>
              <div>
                <label className="f">To</label>
                <input type="time" value={w.to} onChange={(e) => setW(i, { to: e.target.value })} />
              </div>
            </div>
            <div className="btns" style={{ marginTop: 8 }}>
              {DAYS.map((d, j) => (
                <button key={d} type="button" className={`btn sm ${w.days.length === 0 || w.days.includes(j) ? "" : "alt"}`}
                  onClick={() => {
                    const all = w.days.length === 0 ? [0, 1, 2, 3, 4, 5, 6] : w.days;
                    const next = all.includes(j) ? all.filter((x) => x !== j) : [...all, j].sort();
                    setW(i, { days: next.length === 7 ? [] : next });
                  }}>{d}</button>
              ))}
            </div>
            <div className="inline" style={{ marginTop: 10 }}>
              <Seg xs value={w.mode} options={MODES} onChange={(v) => setW(i, { mode: v })} />
              <select value={w.group} onChange={(e) => setW(i, { group: e.target.value })} style={{ width: "auto" }}>{groupOpts}</select>
              <label className="meta" style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <input type="checkbox" className="ck" checked={w.enabled} onChange={(e) => setW(i, { enabled: e.target.checked })} /> On
              </label>
              <button className="icon-btn" title="Remove" onClick={() => saveWindows(windows.filter((_, j) => j !== i))}><Trash2 size={16} /></button>
            </div>
          </div>
        ))}
        <div className="row" style={{ marginTop: 10 }}>
          <div>
            <label className="f">Eco clock (% of normal)</label>
            <input type="number" min={30} max={100} value={f("eco_pct")} onChange={(e) => setF("eco_pct", e.target.value)} />
          </div>
          <div>
            <label className="f">Low power clock (%)</label>
            <input type="number" min={10} max={100} value={f("low_pct")} onChange={(e) => setF("low_pct", e.target.value)} />
          </div>
          <div />
        </div>
        <div className="btns" style={{ marginTop: 12 }}>
          <button className="btn" onClick={() => { put({ eco_pct: f("eco_pct"), low_pct: f("low_pct") }, ""); saveWindows(windows); }}>Save schedule</button>
          <span className="meta">AxeOS miners restart to change clock. AxeForge's auto-tune is paused during a window.</span>
        </div>
      </div>

      {/* ---------------- price rule */}
      <div className="card mb">
        <h3>Electricity price {p && <span className="meta" style={{ textTransform: "none", letterSpacing: 0 }}>now {p.currency}{p.value.toFixed(3)}/kWh · {p.source}</span>}</h3>
        <p className="meta" style={{ marginTop: 0 }}>Slows the miners down while power costs more than your limit. Nord Pool and aWATTar prices are wholesale, without taxes or grid fees; Tibber's are what you pay.</p>
        <div className="row">
          <div>
            <label className="f">Price source</label>
            <select value={f("price_source")} onChange={(e) => setF("price_source", e.target.value)}>
              <option value="off">Off</option>
              <option value="nordpool">Nord Pool (Nordics, Baltics)</option>
              <option value="awattar">aWATTar (Germany, Austria)</option>
              <option value="tibber">Tibber</option>
            </select>
          </div>
          <div>
            <label className="f">{f("price_source") === "tibber" ? "Tibber API token" : f("price_source") === "awattar" ? "Country (de or at)" : "Area (SE3, NO1, FI, DK1…)"}</label>
            {f("price_source") === "tibber" ? (
              <input type="password" value={f("price_token")} onChange={(e) => setF("price_token", e.target.value)} placeholder={secretHint("price_token", "from developer.tibber.com")} autoComplete="off" />
            ) : (
              <input value={f("price_area")} onChange={(e) => setF("price_area", e.target.value)} placeholder={f("price_source") === "awattar" ? "de" : "SE3"} />
            )}
          </div>
          <div>
            <label className="f">Slow down above (per kWh)</label>
            <input type="number" step="0.01" min={0} value={f("price_max")} onChange={(e) => setF("price_max", e.target.value)} />
          </div>
        </div>
        <div className="inline" style={{ marginTop: 10 }}>
          <Seg xs value={(f("price_mode") || "eco") as Mode} options={MODES} onChange={(v) => setF("price_mode", v)} />
          <select value={f("price_group")} onChange={(e) => setF("price_group", e.target.value)} style={{ width: "auto" }}>{groupOpts}</select>
          <button className="btn" onClick={() => put({ price_source: f("price_source"), price_area: f("price_area"), price_token: f("price_token"), price_max: f("price_max"), price_mode: f("price_mode") || "eco", price_group: f("price_group") })}>Save</button>
        </div>
      </div>

      {miners.length > 0 && (
        <div className="card mb">
          <h3>Right now</h3>
          <div className="scroll-x">
            <table className="tbl">
              <thead>
                <tr><th>Miner</th><th>Mode</th><th className="hide-sm">Why</th><th className="num">Recovery restarts (24 h)</th></tr>
              </thead>
              <tbody>
                {miners.map((m) => (
                  <tr key={m.id}>
                    <td>{m.name}{m.group && <span className="tag" style={{ marginLeft: 8 }}>{m.group}</span>}</td>
                    <td className={m.mode === "full" ? "good" : "warn"}>{modeLabel(m.mode)}{m.wanted !== m.mode ? ` → ${modeLabel(m.wanted)}` : ""}</td>
                    <td className="hide-sm meta">{m.why || "–"}</td>
                    <td className="num">{m.recovery_restarts_24h}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* ---------------- alerts */}
      <div className="card">
        <h3><span><Bell size={13} style={{ verticalAlign: "-2px" }} /> Phone alerts</span></h3>
        <p className="meta" style={{ marginTop: 0 }}>Sends the activity feed to your phone. Fill in one or more. Several events at once arrive as one message.</p>
        <div className="row">
          <div>
            <label className="f">Telegram bot token</label>
            <input type="password" value={f("alert_telegram_token")} onChange={(e) => setF("alert_telegram_token", e.target.value)} placeholder={secretHint("alert_telegram_token", "from @BotFather")} autoComplete="off" />
          </div>
          <div>
            <label className="f">Telegram chat ID</label>
            <input value={f("alert_telegram_chat")} onChange={(e) => setF("alert_telegram_chat", e.target.value)} placeholder="from @userinfobot" />
          </div>
          <div />
        </div>
        <div className="row">
          <div style={{ gridColumn: "span 2" }}>
            <label className="f">Discord webhook URL</label>
            <input type="password" value={f("alert_discord")} onChange={(e) => setF("alert_discord", e.target.value)} placeholder={secretHint("alert_discord", "https://discord.com/api/webhooks/…")} autoComplete="off" />
          </div>
          <div>
            <label className="f">ntfy topic or URL</label>
            <input type="password" value={f("alert_ntfy")} onChange={(e) => setF("alert_ntfy", e.target.value)} placeholder={secretHint("alert_ntfy", "my-miners-8h2k")} autoComplete="off" />
          </div>
        </div>
        <div className="btns" style={{ marginTop: 12 }}>
          <button className="btn" onClick={() => put({ alert_telegram_token: f("alert_telegram_token"), alert_telegram_chat: f("alert_telegram_chat"), alert_discord: f("alert_discord"), alert_ntfy: f("alert_ntfy") })}>Save</button>
          <button className="btn alt" onClick={async () => { try { await api("/alerts/test", { body: {} }); toast("Test sent", "ok"); } catch (e: any) { toast(e.message, "err"); } }}><Send size={15} /> Send a test</button>
          {["alert_telegram_token", "alert_discord", "alert_ntfy"].some((k) => s[`${k}_set`] === "1") && (
            <button className="btn alt sm" onClick={() => put({ alert_telegram_token: "__clear__", alert_discord: "__clear__", alert_ntfy: "__clear__", alert_telegram_chat: "" }, "Alerts removed")}>Remove all</button>
          )}
        </div>
        <label className="f" style={{ marginTop: 16 }}>Send these</label>
        <div className="btns">
          {kinds.map((k) => (
            <button key={k.kind} type="button" className={`btn sm ${kindsOn.includes(k.kind) ? "" : "alt"}`} onClick={() => toggleKind(k.kind, !kindsOn.includes(k.kind))}>{k.label}</button>
          ))}
        </div>
        <Switch
          title="Daily summary"
          desc={`Fleet hashrate, energy, uptime and anything that needs a look, every day at ${f("alert_summary_hour") || 20}:00.`}
          on={f("alert_summary") === "1"}
          onChange={(v) => put({ alert_summary: v ? "1" : "0" })}
        />
        <div className="inline">
          <label className="f" style={{ margin: 0 }}>Hour</label>
          <input type="number" min={0} max={23} value={f("alert_summary_hour")} onChange={(e) => setF("alert_summary_hour", e.target.value)} style={{ maxWidth: 90 }} />
          <button className="btn alt sm" onClick={() => put({ alert_summary_hour: f("alert_summary_hour") })}>Save</button>
        </div>
      </div>
      {overview && overview.miners.length === 0 && <p className="note">Add miners first; automation acts on the miners in AxeMobile.</p>}
    </>
  );
}
