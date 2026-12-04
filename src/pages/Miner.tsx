import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { ArrowLeft, Copy, Download, ExternalLink, Gauge as GaugeIcon, History, Pencil, RotateCcw, Save, Waves } from "lucide-react";
import { api, openExternal, type AppEvent, type Backup, type Point } from "@/api";
import { useApp } from "@/App";
import { usePoll, useLocal } from "@/hooks";
import { Chart } from "@/components/Chart";
import { Gauge } from "@/components/Gauge";
import { ConfirmButton, KindTag, LoginDialog, Modal, Seg, StatusPill } from "@/components/bits";
import { useToast } from "@/components/Toast";
import { ago, diff, displayName, hash, num, tempTone, uptime } from "@/format";
import { Events, RANGES } from "./Dashboard";
import { IssueList, UpdateTag, availTone, levelTone, pct } from "@/components/health";
import { FirmwareProgress, startUpdate } from "@/components/Firmware";

function pctBar(v: number | null | undefined, max: number, tone = "") {
  const p = v ? Math.min(100, (v / max) * 100) : 0;
  return (
    <div className="bar">
      <i style={{ width: `${p}%`, background: tone ? `hsl(var(--${tone}))` : undefined }} />
    </div>
  );
}

const toneVar = (t: string) => (t === "bad" ? "destructive" : t === "warn" ? "warning" : t === "good" ? "success" : "");

export default function MinerPage() {
  const { id } = useParams();
  const mid = Number(id);
  const { overview, reload, health, reloadHealth } = useApp();
  const toast = useToast();
  const nav = useNavigate();
  const [range, setRange] = useLocal<"1h" | "6h" | "24h" | "7d" | "30d">("miner-range", "1h");
  const [chartKey, setChartKey] = useLocal<"hashrate" | "temp" | "power">("miner-chart", "hashrate");
  const hist = usePoll(() => api<Point[]>(`/miners/${mid}/history?range=${range}`), 15000, [mid, range]);
  const ev = usePoll(() => api<AppEvent[]>(`/events?miner=${mid}&limit=15`), 15000, [mid]);
  const [login, setLogin] = useState(false);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [grp, setGrp] = useState("");
  const backups = usePoll(() => api<Backup[]>(`/miners/${mid}/backups`), 60000, [mid]);
  const [copyFrom, setCopyFrom] = useState<Backup | null>(null);
  const [targets, setTargets] = useState<number[]>([]);
  const [what, setWhat] = useState({ pools: true, tuning: true });
  const [busy, setBusy] = useState(false);

  const m = overview?.miners.find((x) => x.id === mid);
  if (!overview) return <div className="card empty">Loading…</div>;
  if (!m) {
    return (
      <div className="card empty">
        <div>
          <p>That miner is not in the list any more.</p>
          <Link to="/" className="btn alt">Back to dashboard</Link>
        </div>
      </div>
    );
  }
  const s = m.snap;
  const h = health[m.id];
  const online = m.online && !!s;
  const rejPct = s && (s.accepted ?? 0) + (s.rejected ?? 0) > 0 ? ((s.rejected ?? 0) / ((s.accepted ?? 0) + (s.rejected ?? 0))) * 100 : null;
  // a linked smart plug's wall reading wins: it includes the power supply's losses
  const watts = m?.wall ?? s?.power ?? null;
  const eff = watts && s?.hashrate ? watts / (s.hashrate / 1000) : null;

  const restart = async () => {
    try {
      const r = await api<{ message: string }>(`/miners/${mid}/restart`, { body: {} });
      toast(r.message || "Restarting", "ok");
      reloadHealth();
    } catch (e: any) {
      toast(e.message, "err");
    }
  };
  const remove = async () => {
    await api(`/miners/${mid}`, { method: "DELETE" });
    await reload();
    toast(`Removed ${displayName(m)}`);
    nav("/swarm");
  };
  const saveName = async () => {
    if (renaming === null) return;
    await api(`/miners/${mid}`, { method: "PATCH", body: { name: renaming, group: grp } });
    setRenaming(null);
    reload();
  };

  return (
    <>
      <header className="top">
        <h1>
          <Link to="/" className="back" title="Back"><ArrowLeft size={20} /></Link>
          <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{displayName(m)}</span>
          <button className="icon-btn" title="Rename" onClick={() => { setRenaming(m.name); setGrp(m.grp); }}><Pencil /></button>
          <small className="hide-sm">{m.model} · {m.ip}</small>
        </h1>
        <KindTag kind={m.kind} />
        <StatusPill m={m} />
      </header>

      {m.needs_login && (
        <div className="info">
          This miner has two-factor login on. <a href="#" onClick={(e) => { e.preventDefault(); setLogin(true); }}>Log in</a> so AxeMobile can read and change it.
        </div>
      )}
      {!m.online && !m.needs_login && <div className="banner">Not answering{m.error ? `: ${m.error}` : ""}. Last data is shown below.</div>}
      {s?.fault && <div className="banner">Fault: {s.fault}</div>}

      <div className="hero">
        <div className="card">
          <Gauge value={online ? s!.hashrate : null} max={Math.max(s?.expected ?? 0, s?.hashrate ?? 0) || 1} sub={s?.expected ? `expected ${hash(s.expected).join(" ")}` : "hashrate"} />
        </div>
        <div className="card">
          <span className="accent" />
          <h3>
            History
            <span className="inline">
              <Seg xs value={chartKey} options={[["hashrate", "Hashrate"], ["temp", "Temp"], ["power", "Power"]]} onChange={setChartKey} />
              <Seg xs value={range} options={RANGES} onChange={setRange} />
            </span>
          </h3>
          <Chart points={hist.data ?? []} main={chartKey} second={chartKey === "hashrate" ? "temp" : undefined} height={180} />
        </div>
      </div>

      <div className="grid g4 mb">
        <div className="card">
          <h3>ASIC temp</h3>
          <div className={`big ${tempTone(s?.temp)}`}>{num(s?.temp, 1)}<small>°C</small></div>
          {pctBar(s?.temp, 85, toneVar(tempTone(s?.temp)))}
        </div>
        <div className="card">
          <h3>VR temp</h3>
          <div className={`big ${tempTone(s?.vr_temp ? s.vr_temp - 15 : null)}`}>{num(s?.vr_temp, 1)}<small>°C</small></div>
          {pctBar(s?.vr_temp, 110)}
        </div>
        <div className="card">
          <h3>{m.wall !== null ? "Power at the wall" : "Power"}</h3>
          <div className="big">{num(watts, 1)}<small>W</small></div>
          <div className="sub">
            {eff ? `${num(eff, 1)} J/TH` : "–"} · {num(s?.vin, 2)} V in
            {m.wall !== null && s?.power ? <><br />The miner says {num(s.power, 1)} W ({num(((m.wall - s.power) / m.wall) * 100, 0)}% lost in the power supply)</> : null}
          </div>
        </div>
        <div className="card">
          <h3>Fan</h3>
          <div className="big">{s?.fan_rpm ? Math.round(s.fan_rpm) : "–"}<small>RPM</small></div>
          {pctBar(s?.fan_pct, 100)}
          <div className="sub">{num(s?.fan_pct, 0)}%</div>
        </div>
      </div>

      <div className="grid g3 mb">
        <div className="card">
          <h3>Now mining <span className={`dot ${s?.pool_connected === false ? "off" : online ? "ok" : ""}`} /></h3>
          <div className="kv">
            <div>Pool</div><div title={s?.pool_host}>{s?.pool_host || "–"}</div>
            {s?.pool_user && (<><div>Worker</div><div title={s.pool_user}>{s.pool_user}</div></>)}
            <div>Pool diff</div><div>{diff(s?.pool_diff)}</div>
            <div>Accepted</div><div>{s?.accepted ? Math.round(s.accepted).toLocaleString() : "–"}</div>
            <div>Rejected</div><div>{s?.rejected !== null && s?.rejected !== undefined ? `${Math.round(s.rejected)}${rejPct !== null ? ` (${num(rejPct, 2)}%)` : ""}` : "–"}</div>
            <div>Block</div><div>{s?.block_height ? s.block_height.toLocaleString() : "–"}</div>
          </div>
        </div>
        <div className="card">
          <h3>Best shares</h3>
          <div className="big">{diff(Math.max(m.best_diff, s?.best_diff ?? 0))}</div>
          <div className="sub">all time</div>
          <div className="kv" style={{ marginTop: 12 }}>
            <div>This session</div><div>{diff(s?.session_best)}</div>
            <div>Network</div><div>{diff(s?.network_diff)}</div>
            <div>Blocks found</div><div>{Math.max(m.blocks, s?.blocks ?? 0)}</div>
          </div>
        </div>
        <div className="card">
          <h3>Device</h3>
          <div className="kv">
            <div>Board</div><div>{s?.model || m.model || "–"}</div>
            <div>ASIC</div><div>{s?.asic_model ? `${s.asic_count ?? 1}× ${s.asic_model}` : "–"}</div>
            <div>Clock</div><div>{s?.freq ? `${Math.round(s.freq)} MHz @ ${Math.round(s.core_mv ?? 0)} mV` : "–"}</div>
            <div>Firmware</div><div>{s?.version ? `${m.kind === "axeforge" ? "AxeForge" : "AxeOS"} ${s.version}` : "–"}<UpdateTag u={h?.update} /></div>
            <div>Uptime</div><div>{uptime(s?.uptime)}</div>
            <div>Wi-Fi</div><div>{s?.rssi ? `${s.ssid || ""} ${Math.round(s.rssi)} dBm` : "–"}</div>
          </div>
        </div>
      </div>

      <FirmwareProgress miners={overview.miners} only={m.id} />

      <div className="grid g2 mb">
        <div className="card">
          <h3>Health {h && <span className={`score ${levelTone(h.level)}`}>{h.score}</span>}</h3>
          {h ? <IssueList issues={h.issues} empty="Nothing to fix. It's running well." /> : <div className="meta">Checking…</div>}
          {h?.update && m.online && (
            <div className="btns" style={{ marginTop: 10 }}>
              <ConfirmButton className="btn sm" confirm={`Update to ${h.update.latest}?`} onConfirm={async () => {
                try { await startUpdate([m.id]); toast("Updating firmware", "ok"); } catch (e: any) { toast(e.message, "err"); }
              }}>Update firmware to {h.update.latest}</ConfirmButton>
              <span className="meta">{m.kind === "axeforge" ? "AxeForge updates itself." : "AxeMobile sends the file from GitHub."} It restarts when done.</span>
            </div>
          )}
        </div>
        <div className="card">
          <h3>Uptime <Link to="/reports" className="meta" style={{ textTransform: "none", letterSpacing: 0 }}>Reports</Link></h3>
          <div className="kv">
            <div>Unplanned reboots, 24 h</div><div className={h && h.reboots_24h > 1 ? "warn" : ""}>{h?.reboots_24h ?? "–"}</div>
            <div>Unplanned reboots, 7 days</div><div>{h?.reboots_7d ?? "–"}</div>
            <div>Running for</div><div>{online ? uptime(s?.uptime) : "–"}</div>
          </div>
          <div className="avail">
            <div><span>24 h</span><b className={availTone(h?.availability_24h)}>{pct(h?.availability_24h)}</b></div>
            <div><span>7 days</span><b className={availTone(h?.availability_7d)}>{pct(h?.availability_7d)}</b></div>
            <div><span>30 days</span><b className={availTone(h?.availability_30d)}>{pct(h?.availability_30d)}</b></div>
          </div>
          <p className="note">Share of AxeMobile's readings it answered. Restarts sent from AxeMobile don't count as reboots.</p>
        </div>
      </div>

      <div className="card mb">
        <h3>
          <span><History size={13} style={{ verticalAlign: "-2px" }} /> Config backups</span>
          <button className="btn alt sm" disabled={busy || !m.online} onClick={async () => {
            setBusy(true);
            try { await api(`/miners/${mid}/backups`, { body: { note: "manual" } }); toast("Backed up", "ok"); backups.reload(); } catch (e: any) { toast(e.message, "err"); } finally { setBusy(false); }
          }}><Save size={14} /> Back up now</button>
        </h3>
        <p className="meta" style={{ marginTop: 0 }}>Pools and tuning, saved once a day and whenever you ask. Restore after a reflash, or copy to another miner. Pool passwords aren't readable, so they're left as they are.</p>
        {(backups.data ?? []).length === 0 ? (
          <div className="meta">No backups yet.</div>
        ) : (
          <table className="tbl">
            <tbody>
              {(backups.data ?? []).slice(0, 6).map((b) => (
                <tr key={b.id}>
                  <td>{new Date(b.ts * 1000).toLocaleString()} <span className="meta">· {ago(b.ts)}</span></td>
                  <td className="meta hide-sm">{b.note}</td>
                  <td className="num">
                    <span className="btns" style={{ justifyContent: "flex-end", margin: 0 }}>
                      <ConfirmButton className="btn alt sm" confirm="Restore it?" onConfirm={async () => {
                        try {
                          const r = await api<{ results: { ok: boolean; message: string }[] }>(`/backups/${b.id}/restore`, { body: {} });
                          const x = r.results[0];
                          toast(x?.message ?? "Done", x?.ok ? "ok" : "err");
                        } catch (e: any) { toast(e.message, "err"); }
                      }}>Restore</ConfirmButton>
                      {overview.miners.length > 1 && <button className="btn alt sm" onClick={() => { setCopyFrom(b); setTargets([]); }}><Copy size={13} /> Copy to…</button>}
                      <button className="icon-btn" title="Download" onClick={async () => {
                        const d = await api(`/backups/${b.id}`);
                        const a = document.createElement("a");
                        a.href = URL.createObjectURL(new Blob([JSON.stringify(d, null, 2)], { type: "application/json" }));
                        a.download = `${displayName(m)}-backup-${new Date(b.ts * 1000).toISOString().slice(0, 10)}.json`;
                        a.click();
                      }}><Download size={15} /></button>
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="grid g2">
        <div className="card">
          <h3>Actions</h3>
          <div className="btns">
            <Link className="btn alt" to={`/pools/${m.id}`}><Waves /> Pools</Link>
            <Link className="btn alt" to={`/tuning/${m.id}`}><GaugeIcon /> Tuning</Link>
            <button className="btn alt" onClick={() => openExternal(`http://${m.ip}/`)}><ExternalLink /> Open miner page</button>
            <ConfirmButton confirm="Click again to restart" onConfirm={restart}><RotateCcw size={16} /> Restart</ConfirmButton>
          </div>
          <div className="btns" style={{ marginTop: 18 }}>
            <ConfirmButton className="btn alt sm" confirm="Remove and delete its history?" onConfirm={remove}>Remove from AxeMobile</ConfirmButton>
          </div>
        </div>
        <div className="card">
          <h3>Activity</h3>
          <Events events={ev.data ?? []} />
        </div>
      </div>

      {login && <LoginDialog miner={m} onClose={() => setLogin(false)} onDone={reload} />}
      {copyFrom && (
        <Modal onClose={() => setCopyFrom(null)}>
          <h2>Copy {displayName(m)}'s setup</h2>
          <p className="meta">From the backup of {new Date(copyFrom.ts * 1000).toLocaleString()}. Tuning only goes to miners of the same model ({m.model}).</p>
          <div className="btns">
            <button type="button" className={`btn sm ${what.pools ? "" : "alt"}`} onClick={() => setWhat({ ...what, pools: !what.pools })}>Pools</button>
            <button type="button" className={`btn sm ${what.tuning ? "" : "alt"}`} onClick={() => setWhat({ ...what, tuning: !what.tuning })}>Tuning</button>
          </div>
          {overview.miners.filter((x) => x.id !== m.id).map((x) => (
            <label key={x.id} className="switch" style={{ cursor: "pointer" }}>
              <div><b>{displayName(x)}</b><span>{x.model} · {x.ip}{x.model !== m.model && what.tuning ? " · different model, pools only" : ""}</span></div>
              <input type="checkbox" className="tg" checked={targets.includes(x.id)} onChange={(e) => setTargets(e.target.checked ? [...targets, x.id] : targets.filter((t) => t !== x.id))} />
            </label>
          ))}
          <div className="btns" style={{ marginTop: 14 }}>
            <button className="btn" disabled={!targets.length || busy || (!what.pools && !what.tuning)} onClick={async () => {
              setBusy(true);
              try {
                let ok = 0;
                const errs: string[] = [];
                for (const t of targets) {
                  const tm = overview.miners.find((x) => x.id === t);
                  const tuning = what.tuning && tm?.model === m.model;
                  if (!what.pools && !tuning) continue;
                  const r = await api<{ results: { ok: boolean; message: string }[] }>(`/backups/${copyFrom.id}/restore`, { body: { miners: [t], pools: what.pools, tuning } });
                  if (r.results[0]?.ok) ok++;
                  else errs.push(`${tm ? displayName(tm) : t}: ${r.results[0]?.message}`);
                }
                toast(errs.length ? `${ok} done, ${errs.length} failed. ${errs[0]}` : `Copied to ${ok} miner${ok === 1 ? "" : "s"}`, errs.length ? "err" : "ok");
                if (!errs.length) setCopyFrom(null);
              } finally { setBusy(false); }
            }}>Copy to {targets.length || ""}</button>
            <button className="btn alt" onClick={() => setCopyFrom(null)}>Cancel</button>
          </div>
        </Modal>
      )}
      {renaming !== null && (
        <Modal onClose={() => setRenaming(null)}>
          <h2>Rename</h2>
          <p className="meta">Only changes the name in AxeMobile, not the miner's hostname.</p>
          <label className="f">Name</label>
          <input autoFocus value={renaming} onChange={(e) => setRenaming(e.target.value)} onKeyDown={(e) => e.key === "Enter" && saveName()} placeholder={m.ip} />
          <label className="f">Group</label>
          <input list="axe-groups-m" value={grp} onChange={(e) => setGrp(e.target.value)} onKeyDown={(e) => e.key === "Enter" && saveName()} placeholder="none" />
          <datalist id="axe-groups-m">{[...new Set(overview.miners.map((x) => x.grp).filter(Boolean))].map((g) => <option key={g} value={g} />)}</datalist>
          <div className="btns" style={{ marginTop: 14 }}>
            <button className="btn" onClick={saveName}>Save</button>
            <button className="btn alt" onClick={() => setRenaming(null)}>Cancel</button>
          </div>
        </Modal>
      )}
    </>
  );
}
