import { Play, Square } from "lucide-react";
import { api } from "@/api";
import { usePoll } from "@/hooks";
import { ConfirmButton } from "./bits";
import { useToast } from "./Toast";
import { hashStr, num } from "@/format";

interface Step {
  freq: number;
  mv: number;
  hashrate: number | null;
  power: number | null;
  efficiency: number | null;
  temp: number | null;
  stable: boolean;
  note: string;
}
interface Run {
  miner_id: number;
  name: string;
  running: boolean;
  step: number;
  steps: Step[];
  status: string;
  started: number;
  finished: number;
  base_freq: number;
  base_mv: number;
  best: number | null;
}

/** The efficiency tuner for one miner. */
export function TunerCard({ minerId, online }: { minerId: number; online: boolean }) {
  const toast = useToast();
  const run = usePoll(() => api<Run | null>("/tuner"), 5000);
  const r = run.data;
  const mine = r && r.miner_id === minerId ? r : null;
  const other = r && r.running && r.miner_id !== minerId;

  const start = async (quick: boolean) => {
    try {
      await api(`/miners/${minerId}/tune`, { body: { quick } });
      toast("Tuner started", "ok");
      run.reload();
    } catch (e: any) {
      toast(e.message, "err");
    }
  };
  const apply = async (i: number) => {
    try {
      const x = await api<{ message: string }>("/tuner/apply", { body: { step: i } });
      toast(x.message, "ok");
    } catch (e: any) {
      toast(e.message, "err");
    }
  };
  const base = mine?.steps[0]?.efficiency;

  return (
    <div className="card mb">
      <h3>
        Efficiency tuner
        {mine?.running ? (
          <button className="btn alt sm" onClick={async () => { await api("/tuner/stop", { body: {} }); run.reload(); }}><Square size={13} /> Stop</button>
        ) : (
          <span className="btns" style={{ margin: 0 }}>
            <ConfirmButton className="btn alt sm" confirm="Start? (about 25 min)" onConfirm={() => start(true)} disabled={!online || !!other}><Play size={13} /> Quick</ConfirmButton>
            <ConfirmButton className="btn sm" confirm="Start? (about 70 min)" onConfirm={() => start(false)} disabled={!online || !!other}><Play size={13} /> Full</ConfirmButton>
          </span>
        )}
      </h3>
      <p className="meta" style={{ marginTop: 0 }}>
        Tries a few clock and core voltage pairs at and below the current one, measures each for a few minutes, and shows which gives the best J/TH while
        hashing at least 92% of expected. Steps that get too hot stop early. The miner's own setting goes back at the end; nothing changes for good until you pick a result.
      </p>
      {other && <div className="meta">The tuner is busy with {r!.name}.</div>}
      {mine && (
        <>
          <div className="meta" style={{ marginBottom: 8 }}>{mine.status}</div>
          <div className="scroll-x">
            <table className="tbl">
              <thead>
                <tr><th>Clock</th><th>Core</th><th className="num">Hashrate</th><th className="num">Power</th><th className="num">J/TH</th><th className="num hide-sm">Temp</th><th /></tr>
              </thead>
              <tbody>
                {mine.steps.map((s, i) => {
                  const now = mine.running && i === mine.step;
                  const best = mine.best === i;
                  return (
                    <tr key={i} className={best ? "total" : ""}>
                      <td>{Math.round(s.freq)} MHz{i === 0 && <span className="meta"> (now)</span>}</td>
                      <td>{Math.round(s.mv)} mV</td>
                      <td className="num">{s.hashrate ? hashStr(s.hashrate) : "–"}</td>
                      <td className="num">{s.power ? `${num(s.power, 1)} W` : "–"}</td>
                      <td className={`num ${best ? "good" : ""}`}>{s.efficiency ? num(s.efficiency, 1) : "–"}{best && base && s.efficiency && i !== 0 ? <div className="meta">{num(((base - s.efficiency) / base) * 100, 0)}% better</div> : null}</td>
                      <td className="num hide-sm">{s.temp ? `${num(s.temp, 0)}°` : "–"}</td>
                      <td className="num">
                        {now ? <span className="pill warn">testing</span>
                          : s.hashrate === null && !s.note.includes("°") && s.note !== "stopped" && !s.stable ? <span className="meta">{s.note}</span>
                          : s.stable ? (!mine.running && i !== 0 ? <ConfirmButton className="btn alt sm" confirm="Use it?" onConfirm={() => apply(i)}>Use this</ConfirmButton> : <span className="good">stable</span>)
                          : <span className="bad" title={s.note}>{s.note || "unstable"}</span>}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </>
      )}
    </div>
  );
}
