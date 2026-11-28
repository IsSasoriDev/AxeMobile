import { api, type Miner } from "@/api";
import { usePoll } from "@/hooks";
import { displayName } from "@/format";

export interface OtaProgress {
  running: boolean;
  step: string;
  error: string;
  from: string;
  to: string;
  started: number;
  finished: number;
}

export const startUpdate = (ids: number[]) => api("/firmware/update", { body: { miners: ids } });

/** Firmware update progress for the miners in it, newest first. */
export function FirmwareProgress({ miners, only }: { miners: Miner[]; only?: number }) {
  const p = usePoll(() => api<Record<string, OtaProgress>>("/firmware/progress"), 4000);
  const rows = Object.entries(p.data ?? {})
    .map(([id, x]) => ({ id: Number(id), ...x }))
    .filter((x) => (only ? x.id === only : true))
    .filter((x) => x.running || Date.now() / 1000 - x.finished < 3600)
    .sort((a, b) => b.started - a.started);
  if (!rows.length) return null;
  return (
    <div className="card mb">
      <h3>Firmware updates</h3>
      <table className="tbl">
        <tbody>
          {rows.map((x) => {
            const m = miners.find((y) => y.id === x.id);
            return (
              <tr key={x.id}>
                <td><b>{m ? displayName(m) : x.id}</b>{x.from && <span className="meta"> {x.from} → {x.to}</span>}</td>
                <td className={x.error ? "bad" : x.running ? "warn" : "good"}>{x.error ? `${x.step}: ${x.error}` : x.step}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <p className="note">Miners update one at a time. Each has to come back mining on the new version before the next starts; if one fails, the rest are left alone.</p>
    </div>
  );
}
