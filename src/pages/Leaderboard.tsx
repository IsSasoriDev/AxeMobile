import { Fragment, useState } from "react";
import { Globe, LogOut, ShieldCheck } from "lucide-react";
import { api } from "@/api";
import { usePoll, useLocal } from "@/hooks";
import { ConfirmButton, Seg } from "@/components/bits";
import { useToast } from "@/components/Toast";
import { ago, diff, hashStr, num } from "@/format";

interface Lb {
  shares: { miner_id: number; miner: string; ts: number; diff: number }[];
  miners: { id: number; name: string; model: string; best_diff: number; blocks: number }[];
}

interface WorldRow {
  rank: number | null;
  id: string;
  name: string;
  country: string;
  best: number;
  verified_best: number;
  week_best: number;
  hashrate: number;
  miners: number;
  blocks: number;
}
interface World {
  board: string;
  entries: WorldRow[];
  total: number;
  me?: WorldRow;
  joined: boolean;
  my_id: string;
}

interface Luck {
  days: { date: string; best: number | null; expected: number; luck: number | null }[];
  miners: { id: number; name: string; today: number; week: number; ever: number; expected_today: number }[];
  eta: { diff: number; secs: number | null }[];
  block_eta_secs: number | null;
  histogram: { exp: number; n: number }[];
  hashrate: number;
}

type Tab = "world" | "fleet" | "luck";
type Board = "verified" | "week" | "best" | "hashrate";

const medal = ["#ffc83c", "#c8d2e1", "#d68c50"];

function Rank({ n }: { n: number | null }) {
  const c = n ? medal[n - 1] : undefined;
  return (
    <span className="rank" style={c ? { color: c, borderColor: c, background: `${c}22` } : undefined}>
      {n ?? "–"}
    </span>
  );
}

const flag = (cc: string) => (cc && /^[A-Z]{2}$/.test(cc) ? String.fromCodePoint(...[...cc].map((c) => 0x1f1a5 + c.charCodeAt(0))) : "");

export function duration(s: number | null | undefined): string {
  if (!s || !isFinite(s)) return "–";
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min`;
  if (s < 86400 * 2) return `${num(s / 3600, 1)} h`;
  if (s < 86400 * 365 * 2) return `${Math.round(s / 86400).toLocaleString()} days`;
  return `${Math.round(s / 86400 / 365).toLocaleString()} years`;
}

function WorldTab() {
  const toast = useToast();
  const [board, setBoard] = useLocal<Board>("world-board", "verified");
  const w = usePoll(() => api<World>(`/world?board=${board}`), 120000, [board]);
  const [name, setName] = useState("");
  const [country, setCountry] = useState("");
  const [busy, setBusy] = useState(false);

  const join = async () => {
    setBusy(true);
    try {
      await api("/world/join", { body: { name, country } });
      toast("You're on the leaderboard", "ok");
      w.reload();
    } catch (e: any) {
      toast(e.message, "err");
    } finally {
      setBusy(false);
    }
  };
  const leave = async () => {
    try {
      await api("/world/leave", { body: {} });
      toast("Left the leaderboard; your entry is deleted", "ok");
      w.reload();
    } catch (e: any) {
      toast(e.message, "err");
    }
  };
  const value = (r: WorldRow) =>
    board === "hashrate" ? hashStr(r.hashrate) : diff(board === "verified" ? r.verified_best : board === "week" ? r.week_best : r.best);

  return (
    <>
      {!w.data?.joined && (
        <div className="card mb">
          <h3><span><Globe size={13} style={{ verticalAlign: "-2px" }} /> Join the AxeMobile leaderboard</span></h3>
          <p className="meta" style={{ marginTop: 0 }}>
            Every 30 minutes AxeMobile sends your fleet's name, hashrate, number of miners, best share and blocks. Nothing else: no IP addresses, wallets or
            pools. Shares found on AxePool count as <b>verified</b>, because the server hashes the share itself. Leave any time and your entry is deleted.
          </p>
          <div className="inline">
            <input value={name} onChange={(e) => setName(e.target.value)} maxLength={24} placeholder="Name to show (24 characters)" />
            <input value={country} onChange={(e) => setCountry(e.target.value.toUpperCase())} maxLength={2} placeholder="Country (RO, US…)" style={{ maxWidth: 160 }} />
            <button className="btn" disabled={busy || !name.trim()} onClick={join}>{busy ? "Joining…" : "Join"}</button>
          </div>
        </div>
      )}
      <div className="card">
        <h3>
          <Seg xs value={board} options={[["verified", "Verified best"], ["week", "This week"], ["best", "Claimed best"], ["hashrate", "Hashrate"]]} onChange={setBoard} />
          {w.data?.joined && (
            <ConfirmButton className="btn alt sm" confirm="Leave and delete?" onConfirm={leave}><LogOut size={13} /> Leave</ConfirmButton>
          )}
        </h3>
        <p className="meta" style={{ marginTop: 0 }}>
          {board === "verified" && "Best AxePool shares, each checked by the server from its block header."}
          {board === "week" && "Best verified share since Monday (UTC)."}
          {board === "best" && "Best share each fleet reports. Not checked, so take it with a pinch of salt."}
          {board === "hashrate" && "Fleets heard from in the last day."}
        </p>
        {w.error && <div className="banner">Can't reach the leaderboard: {w.error}</div>}
        {w.data && !w.data.entries.length && <div className="meta">Nobody here yet.</div>}
        <ul className="events">
          {w.data?.entries.map((r) => (
            <li key={r.id} className={r.id === w.data?.my_id ? "me" : ""}>
              <Rank n={r.rank} />
              <span className="msg">
                <b>{flag(r.country)} {r.name}</b>{r.id === w.data?.my_id && <span className="tag" style={{ marginLeft: 6 }}>you</span>}
                <span className="meta"> · {r.miners} miner{r.miners === 1 ? "" : "s"}{r.blocks > 0 ? ` · ${r.blocks} block(s)!` : ""}</span>
              </span>
              <b>{board === "verified" || board === "week" ? <ShieldCheck size={13} style={{ verticalAlign: "-2px", marginRight: 4 }} /> : null}{value(r)}</b>
            </li>
          ))}
        </ul>
        {w.data?.me && !w.data.entries.some((e) => e.id === w.data?.my_id) && (
          <p className="note">You're #{w.data.me.rank ?? "–"} of {w.data.total} with {value(w.data.me)}.</p>
        )}
      </div>
    </>
  );
}

function LuckTab() {
  const l = usePoll(() => api<Luck>("/stats/luck?days=30"), 60000);
  const d = l.data;
  if (!d) return <div className="card empty">{l.error || "Loading…"}</div>;
  const days = [...d.days].reverse();
  const maxHist = Math.max(1, ...d.histogram.map((h) => h.n));
  return (
    <>
      <div className="grid g2 mb">
        <div className="card">
          <h3>How long until</h3>
          <p className="meta" style={{ marginTop: 0 }}>Average wait at the fleet's {hashStr(d.hashrate)}. Any share can be the lucky one.</p>
          <div className="kv">
            {d.eta.map((x) => (
              <Fragment key={x.diff}><div>a {diff(x.diff)} share</div><div>{duration(x.secs)}</div></Fragment>
            ))}
            <div>a block (solo)</div><div>{duration(d.block_eta_secs)}</div>
          </div>
        </div>
        <div className="card">
          <h3>Best share today and this week</h3>
          <table className="tbl">
            <thead><tr><th>Miner</th><th className="num">Today</th><th className="num hide-sm">Expected today</th><th className="num">7 days</th><th className="num">Ever</th></tr></thead>
            <tbody>
              {d.miners.map((m) => (
                <tr key={m.id}>
                  <td>{m.name}</td>
                  <td className={`num ${m.today > m.expected_today && m.today > 0 ? "good" : ""}`}>{diff(m.today)}</td>
                  <td className="num hide-sm meta">{diff(m.expected_today)}</td>
                  <td className="num">{diff(m.week)}</td>
                  <td className="num">{diff(m.ever)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
      <div className="card mb">
        <h3>Luck by day</h3>
        <p className="meta" style={{ marginTop: 0 }}>The fleet's best share each day against the typical best for its hashrate. Above 100% is a lucky day.</p>
        <table className="tbl">
          <thead><tr><th>Day</th><th className="num">Best</th><th className="num hide-sm">Typical</th><th className="num" style={{ width: "40%" }}>Luck</th></tr></thead>
          <tbody>
            {days.map((x) => (
              <tr key={x.date}>
                <td>{new Date(x.date + "T12:00:00").toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })}</td>
                <td className="num">{diff(x.best)}</td>
                <td className="num hide-sm meta">{diff(x.expected)}</td>
                <td className="num">
                  {x.luck === null ? "–" : (
                    <div className="dbar">
                      <span className="track"><i style={{ width: `${Math.min(100, (Math.log10(x.luck * 10 + 1) / Math.log10(101)) * 100)}%`, background: x.luck >= 1 ? undefined : "hsl(var(--warning))" }} /></span>
                      <span className={x.luck >= 1 ? "good" : ""}>{num(x.luck * 100, 0)}%</span>
                    </div>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {d.histogram.length > 0 && (
        <div className="card">
          <h3>AxePool shares by difficulty</h3>
          <p className="meta" style={{ marginTop: 0 }}>Every share your miners sent to AxePool, grouped by size. Each step to the right is ten times rarer.</p>
          <div className="hist">
            {d.histogram.map((h) => (
              <div key={h.exp} title={`${h.n.toLocaleString()} shares`}>
                <i style={{ height: `${Math.max(2, (Math.log10(h.n + 1) / Math.log10(maxHist + 1)) * 100)}%` }} />
                <span>{diff(10 ** h.exp)}+</span>
                <b>{h.n.toLocaleString()}</b>
              </div>
            ))}
          </div>
        </div>
      )}
    </>
  );
}

function FleetTab() {
  const { data } = usePoll(() => api<Lb>("/leaderboard"), 30000);
  return (
    <div className="grid g2">
      <div className="card">
        <h3>Biggest shares your fleet has found</h3>
        {!data?.shares.length && <div className="meta">Each time a miner beats its best share it lands here.</div>}
        <ul className="events">
          {data?.shares.map((s, i) => (
            <li key={`${s.miner_id}-${s.ts}`}>
              <Rank n={i + 1} />
              <span className="msg"><b>{s.miner}</b></span>
              <b style={{ color: i === 0 ? "hsl(var(--warning))" : undefined }}>{diff(s.diff)}</b>
              <time>{ago(s.ts)}</time>
            </li>
          ))}
        </ul>
      </div>
      <div className="card">
        <h3>Miners by best difficulty</h3>
        <ul className="events">
          {data?.miners.map((m, i) => (
            <li key={m.id}>
              <Rank n={i + 1} />
              <span className="msg"><b>{m.name}</b> <span className="meta">{m.model}{m.blocks > 0 ? ` · ${m.blocks} block(s)!` : ""}</span></span>
              <b>{diff(m.best_diff)}</b>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

export default function Leaderboard() {
  const [tab, setTab] = useLocal<Tab>("lb-tab", "world");
  return (
    <>
      <header className="top">
        <h1>Leaderboard</h1>
        <Seg value={tab} options={[["world", "World"], ["fleet", "Your fleet"], ["luck", "Luck"]]} onChange={setTab} />
      </header>
      {tab === "world" ? <WorldTab /> : tab === "luck" ? <LuckTab /> : <FleetTab />}
    </>
  );
}
