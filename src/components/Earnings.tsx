import { useState } from "react";
import { Download } from "lucide-react";
import { api, download } from "@/api";
import { usePoll } from "@/hooks";
import { Seg } from "./bits";
import { useToast } from "./Toast";
import { diff, hashStr, num } from "@/format";

interface EarnDay {
  date: string;
  hashrate: number;
  difficulty: number | null;
  price: number | null;
  sats: number;
  value: number | null;
  energy_kwh: number;
  cost: number | null;
  net: number | null;
}
interface Earn {
  days: EarnDay[];
  blocks: { date: string; who: string; height: number | null; sats: number; value: number | null }[];
  fiat: string;
  symbol: string;
  power_currency: string;
  total: { sats: number; value: number; cost: number };
}

/** What the fleet would have earned each day, next to its power, plus solo blocks. */
export function EarningsCard({ days }: { days: number }) {
  const toast = useToast();
  const [fiat, setFiat] = useState<string | null>(null);
  const e = usePoll(() => api<Earn>(`/earnings?days=${days}`), 300000, [days, fiat]);
  const d = e.data;
  const cur = fiat ?? d?.fiat ?? "eur";
  const setCur = async (v: string) => {
    await api("/settings", { method: "PUT", body: { earn_fiat: v } }).catch(() => {});
    setFiat(v);
  };
  if (!d) return <div className="card empty">{e.error || "Loading…"}</div>;
  const s = d.symbol;
  const mixed = d.power_currency !== s;
  return (
    <div className="card mt">
      <h3>
        Earnings and power
        <span className="inline">
          <Seg xs value={cur} options={[["eur", "EUR"], ["usd", "USD"]]} onChange={setCur} />
          <button className="btn alt sm" onClick={() => download(`/earnings.csv?days=365`, "axemobile-earnings.csv").catch((x) => toast(x.message, "err"))}><Download size={14} /> CSV for taxes (365 days)</button>
        </span>
      </h3>
      <p className="meta" style={{ marginTop: 0 }}>
        What your fleet's hashrate would have earned on a pay-per-share pool each day (block subsidy only, no fees), at that day's difficulty and Bitcoin price,
        next to the power it used. It's a yardstick, not what any pool paid you.{mixed ? ` Power cost is in ${d.power_currency}, so it isn't subtracted.` : ""}
      </p>
      <div className="grid g3 mb">
        <div><div className="big">{Math.round(d.total.sats).toLocaleString()}<small>sats</small></div><div className="sub">over {days} days</div></div>
        <div><div className="big">{s}{num(d.total.value, 2)}</div><div className="sub">worth on each day</div></div>
        <div><div className="big">{d.power_currency}{num(d.total.cost, 2)}</div><div className="sub">power</div></div>
      </div>
      <div className="scroll-x">
        <table className="tbl">
          <thead>
            <tr><th>Day</th><th className="num">Hashrate</th><th className="num hide-sm">Difficulty</th><th className="num hide-sm">BTC</th><th className="num">Sats</th><th className="num">Worth</th><th className="num">Power</th><th className="num">Net</th></tr>
          </thead>
          <tbody>
            {[...d.days].reverse().map((x) => (
              <tr key={x.date}>
                <td>{new Date(x.date + "T12:00:00").toLocaleDateString(undefined, { day: "numeric", month: "short" })}</td>
                <td className="num">{hashStr(x.hashrate)}</td>
                <td className="num hide-sm meta">{diff(x.difficulty)}</td>
                <td className="num hide-sm meta">{x.price ? `${s}${Math.round(x.price).toLocaleString()}` : "–"}</td>
                <td className="num">{Math.round(x.sats).toLocaleString()}</td>
                <td className="num">{x.value !== null ? `${s}${num(x.value, 2)}` : "–"}</td>
                <td className="num">{x.cost !== null ? `${d.power_currency}${num(x.cost, 2)}` : "–"}</td>
                <td className={`num ${x.net !== null && x.net < 0 ? "bad" : "good"}`}>{x.net !== null ? `${s}${num(x.net, 2)}` : "–"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {d.blocks.length > 0 && (
        <>
          <h3 style={{ marginTop: 16 }}>Solo blocks</h3>
          <table className="tbl">
            <tbody>
              {d.blocks.map((b, i) => (
                <tr key={i}>
                  <td>{b.date}</td>
                  <td>{b.who}{b.height ? ` · #${b.height.toLocaleString()}` : ""}</td>
                  <td className="num">{(b.sats / 1e8).toFixed(8)} BTC</td>
                  <td className="num">{b.value !== null ? `${s}${num(b.value, 2)}` : "–"}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="note">The value on the day you found it, for your records. Fees aren't included for blocks found on other pools.</p>
        </>
      )}
    </div>
  );
}
