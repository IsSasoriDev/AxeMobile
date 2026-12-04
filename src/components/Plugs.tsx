import { useState } from "react";
import { Plug, Plus, Trash2 } from "lucide-react";
import { api, type Miner } from "@/api";
import { usePoll } from "@/hooks";
import { ConfirmButton, Modal, Seg } from "./bits";
import { useToast } from "./Toast";
import { ago, displayName, num } from "@/format";

interface PlugRow {
  id: number;
  name: string;
  kind: "matter" | "tapo";
  address: string;
  node: number;
  endpoint: number;
  user: string;
  miner_id: number | null;
  pass_set: boolean;
  live: { online: boolean; watts: number | null; energy_kwh: number | null; error: string; last_seen: number };
}
interface MatterNode {
  node: number;
  endpoint: number;
  label: string;
}

function AddPlug({ miners, matterUrl, onClose, onDone }: { miners: Miner[]; matterUrl: string; onClose: () => void; onDone: () => void }) {
  const toast = useToast();
  const [kind, setKind] = useState<"matter" | "tapo">("matter");
  const [server, setServer] = useState(matterUrl);
  const [nodes, setNodes] = useState<MatterNode[] | null>(null);
  const [pick, setPick] = useState<MatterNode | null>(null);
  const [code, setCode] = useState("");
  const [ip, setIp] = useState("");
  const [user, setUser] = useState("");
  const [pass, setPass] = useState("");
  const [name, setName] = useState("");
  const [miner, setMiner] = useState<number | "">(miners.length === 1 ? miners[0].id : "");
  const [busy, setBusy] = useState("");

  const find = async () => {
    setBusy("find");
    try {
      const list = await api<MatterNode[]>(`/plugs/matter?server=${encodeURIComponent(server)}`);
      setNodes(list);
      if (list.length === 1) setPick(list[0]);
      if (!list.length) toast("The Matter Server has no plugs that measure power yet. Pair one below.");
    } catch (e: any) {
      toast(e.message, "err");
    } finally {
      setBusy("");
    }
  };
  const pair = async () => {
    setBusy("pair");
    try {
      await api("/plugs/matter/pair", { body: { server, code } });
      toast("Paired", "ok");
      setCode("");
      await find();
    } catch (e: any) {
      toast(e.message, "err");
    } finally {
      setBusy("");
    }
  };
  const add = async () => {
    setBusy("add");
    try {
      const body =
        kind === "matter"
          ? { kind, name: name || pick?.label || "", address: server, node: pick?.node, endpoint: pick?.endpoint, miner_id: miner === "" ? null : miner }
          : { kind, name: name || `Tapo ${ip}`, address: ip, user, pass, miner_id: miner === "" ? null : miner };
      const r = await api<{ reading: { watts: number | null } }>("/plugs", { body });
      toast(`Added, reading ${r.reading.watts !== null ? `${num(r.reading.watts, 1)} W` : "no power yet"}`, "ok");
      onDone();
    } catch (e: any) {
      toast(e.message, "err");
    } finally {
      setBusy("");
    }
  };

  return (
    <Modal onClose={onClose}>
      <h2>Add a smart plug</h2>
      <p className="meta">The plug measures what the miner really draws at the outlet, PSU losses included. AxeMobile then works out J/TH from that.</p>
      <Seg value={kind} options={[["matter", "Matter"], ["tapo", "Tapo (direct)"]]} onChange={(v) => setKind(v)} />
      {kind === "matter" ? (
        <>
          <p className="meta">
            Through a Matter Server (the one Home Assistant uses, or <span className="mono">python-matter-server</span> on its own). Any Matter plug with energy
            monitoring works, like the Tapo P110M.
          </p>
          <label className="f">Matter Server</label>
          <div className="inline">
            <input value={server} onChange={(e) => setServer(e.target.value)} placeholder="ws://192.168.1.20:5580/ws" />
            <button className="btn alt" disabled={!!busy} onClick={find}>{busy === "find" ? "Looking…" : "Find plugs"}</button>
          </div>
          {nodes && nodes.length > 0 && (
            <div className="btns" style={{ marginTop: 10 }}>
              {nodes.map((n) => (
                <button key={n.node} type="button" className={`btn sm ${pick?.node === n.node ? "" : "alt"}`} onClick={() => setPick(n)}>
                  {n.label} <span className="meta">#{n.node}</span>
                </button>
              ))}
            </div>
          )}
          <label className="f" style={{ marginTop: 12 }}>Not paired yet? Matter code</label>
          <div className="inline">
            <input value={code} onChange={(e) => setCode(e.target.value)} placeholder="11-digit code or MT:…" />
            <button className="btn alt" disabled={!!busy || code.trim().length < 8} onClick={pair}>{busy === "pair" ? "Pairing (up to 3 min)…" : "Pair"}</button>
          </div>
          <p className="note">If the plug is already in the Tapo app or another hub, get a fresh code there with "Share" / "Add to another ecosystem".</p>
        </>
      ) : (
        <>
          <p className="meta">Talks to a Tapo energy plug (P110, P110M, P115…) on your network. The plug checks your Tapo account login itself, so it needs your Tapo email and password.</p>
          <div className="row">
            <div>
              <label className="f">Plug IP address</label>
              <input value={ip} onChange={(e) => setIp(e.target.value)} placeholder="192.168.1.60" />
            </div>
            <div>
              <label className="f">Tapo email</label>
              <input value={user} onChange={(e) => setUser(e.target.value)} autoComplete="off" />
            </div>
            <div>
              <label className="f">Tapo password</label>
              <input type="password" value={pass} onChange={(e) => setPass(e.target.value)} autoComplete="new-password" />
            </div>
          </div>
        </>
      )}
      <div className="row" style={{ marginTop: 12 }}>
        <div>
          <label className="f">Name (optional)</label>
          <input value={name} onChange={(e) => setName(e.target.value)} placeholder={kind === "matter" ? pick?.label ?? "Plug" : "Tapo plug"} />
        </div>
        <div style={{ gridColumn: "span 2" }}>
          <label className="f">Measures this miner</label>
          <select value={miner} onChange={(e) => setMiner(e.target.value === "" ? "" : Number(e.target.value))}>
            <option value="">Not linked yet</option>
            {miners.map((m) => <option key={m.id} value={m.id}>{displayName(m)}</option>)}
          </select>
        </div>
      </div>
      <div className="btns" style={{ marginTop: 14 }}>
        <button className="btn" disabled={!!busy || (kind === "matter" ? !pick : !ip.trim() || !user.trim() || !pass)} onClick={add}>{busy === "add" ? "Reading the plug…" : "Add"}</button>
        <button className="btn alt" onClick={onClose}>Cancel</button>
      </div>
    </Modal>
  );
}

/** Smart plugs and which miner each one measures. */
export function PlugsCard({ miners, onChange }: { miners: Miner[]; onChange: () => void }) {
  const toast = useToast();
  const p = usePoll(() => api<{ plugs: PlugRow[]; matter_url: string }>("/plugs"), 10000);
  const [adding, setAdding] = useState(false);
  const plugs = p.data?.plugs ?? [];
  const link = async (id: number, miner: number | null) => {
    try {
      await api(`/plugs/${id}`, { method: "PATCH", body: { miner_id: miner } });
      p.reload();
      onChange();
    } catch (e: any) {
      toast(e.message, "err");
    }
  };
  return (
    <div className="card mb">
      <h3>
        <span><Plug size={13} style={{ verticalAlign: "-2px" }} /> Smart plugs</span>
        <button className="btn alt sm" onClick={() => setAdding(true)}><Plus size={14} /> Add a plug</button>
      </h3>
      {plugs.length === 0 ? (
        <p className="meta" style={{ margin: 0 }}>Put a miner on an energy-monitoring smart plug (Matter, or Tapo directly) to see what it draws at the wall, PSU losses included.</p>
      ) : (
        <table className="tbl">
          <tbody>
            {plugs.map((x) => (
              <tr key={x.id}>
                <td>
                  <div className="name"><span className={`dot ${x.live.online ? "ok" : x.live.error ? "off" : "wait"}`} />{x.name || `Plug ${x.id}`}</div>
                  <div className="meta">{x.kind === "matter" ? `Matter node ${x.node}` : `Tapo · ${x.address}`}{x.live.error ? ` · ${x.live.error}` : ""}</div>
                </td>
                <td className="num"><b>{x.live.watts !== null ? `${num(x.live.watts, 1)} W` : "–"}</b>{x.live.energy_kwh !== null && <div className="meta">{num(x.live.energy_kwh, 2)} kWh {x.kind === "tapo" ? "today" : "total"}</div>}</td>
                <td>
                  <select value={x.miner_id ?? ""} onChange={(e) => link(x.id, e.target.value === "" ? null : Number(e.target.value))} style={{ width: "auto" }}>
                    <option value="">Not linked</option>
                    {miners.map((m) => <option key={m.id} value={m.id}>{displayName(m)}</option>)}
                  </select>
                </td>
                <td className="num meta hide-sm">{x.live.last_seen ? ago(x.live.last_seen) : ""}</td>
                <td className="num">
                  <ConfirmButton className="btn alt sm" confirm="Remove?" onConfirm={async () => { await api(`/plugs/${x.id}`, { method: "DELETE" }); p.reload(); onChange(); }}><Trash2 size={13} /></ConfirmButton>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {adding && <AddPlug miners={miners} matterUrl={p.data?.matter_url ?? ""} onClose={() => setAdding(false)} onDone={() => { setAdding(false); p.reload(); onChange(); }} />}
    </div>
  );
}
