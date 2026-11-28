import { useEffect, useRef, useState } from "react";
import { Download, RotateCcw, Upload } from "lucide-react";
import { api, openExternal } from "@/api";
import { useApp, type Theme } from "@/App";
import { ConfirmButton } from "@/components/bits";
import { useToast } from "@/components/Toast";
import { displayName } from "@/format";
import { usePoll } from "@/hooks";

interface SettingsResp {
  settings: Record<string, string>;
  db: { samples: number; hourly: number; events: number };
}

export default function System() {
  const { overview, theme, setTheme, reload } = useApp();
  const toast = useToast();
  const [s, setS] = useState<SettingsResp | null>(null);
  const [form, setForm] = useState<Record<string, string>>({});
  const [pw, setPw] = useState("");
  const ha = usePoll(() => api<{ connected: boolean; error: string; miners: number; skipped: number }>("/ha"), 10000);
  const fw = usePoll(() => api<{ app: { tag: string; url: string } | null; version: string }>("/firmware"), 300000);
  const file = useRef<HTMLInputElement>(null);

  const load = async () => {
    const r = await api<SettingsResp>("/settings");
    setS(r);
    setForm(r.settings);
  };
  useEffect(() => {
    load().catch((e) => toast(e.message, "err"));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const put = async (patch: Record<string, string>) => {
    const r = await api<{ settings: Record<string, string> }>("/settings", { method: "PUT", body: patch });
    setForm(r.settings);
    if ("intro" in patch) {
      try {
        localStorage.setItem("axemobile-intro", patch.intro);
      } catch {
        /* ignore */
      }
    }
  };

  const saveGeneral = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await put({ poll_secs: form.poll_secs, energy_price: form.energy_price, currency: form.currency });
      toast("Saved", "ok");
      reload();
    } catch (er: any) {
      toast(er.message, "err");
    }
  };

  const exportData = async () => {
    const data = await api("/export");
    const blob = new Blob([JSON.stringify(data, null, 2)], { type: "application/json" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `axemobile-backup-${new Date().toISOString().slice(0, 10)}.json`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };

  const importData = async (f: File) => {
    try {
      const data = JSON.parse(await f.text());
      const r = await api<{ added: number }>("/import", { body: data });
      toast(`Imported ${r.added} miner${r.added === 1 ? "" : "s"}`, "ok");
      reload();
      load();
    } catch (e: any) {
      toast(e.message || "That file isn't an AxeMobile backup", "err");
    }
  };

  const restartAll = async () => {
    const ms = (overview?.miners ?? []).filter((m) => m.online);
    let ok = 0;
    for (const m of ms) {
      try {
        await api(`/miners/${m.id}/restart`, { body: {} });
        ok++;
      } catch (e: any) {
        toast(`${displayName(m)}: ${e.message}`, "err");
      }
    }
    toast(`Restart sent to ${ok} miner${ok === 1 ? "" : "s"}`, "ok");
  };

  const themes: [Theme, string, string, string][] = [
    ["default", "AxeForge", "forge", "Dark glass, cyan and magenta."],
    ["dtv", "DTV Electronics", "dtv", "Black and orange, nebula, comets and the black-hole intro."],
  ];

  return (
    <>
      <header className="top"><h1>System</h1></header>

      <div className="card mb">
        <h3>Theme</h3>
        <div className="themes">
          {themes.map(([id, name, sw, desc]) => (
            <button key={id} type="button" data-state={theme === id ? "on" : "off"} className={`theme-opt ${theme === id ? "on" : ""}`} onClick={() => setTheme(id)}>
              <div className={`sw ${sw}`} />
              <b>{name}</b>
              <span className="meta">{desc}</span>
            </button>
          ))}
        </div>
        <label className="switch" style={{ marginTop: 8 }}>
          <div><b>Intro on start</b><span>The DTV theme plays its black-hole intro, the default theme a short splash.</span></div>
          <input type="checkbox" className="tg" checked={form.intro !== "0"} onChange={(e) => put({ intro: e.target.checked ? "1" : "0" })} />
        </label>
      </div>

      <form className="card mb" onSubmit={saveGeneral}>
        <h3>Monitoring</h3>
        <div className="row">
          <div>
            <label className="f">Read miners every (seconds)</label>
            <input type="number" min={3} max={300} value={form.poll_secs ?? ""} onChange={(e) => setForm({ ...form, poll_secs: e.target.value })} />
          </div>
          <div>
            <label className="f">Electricity price per kWh</label>
            <input type="number" step="0.001" min={0} value={form.energy_price ?? ""} onChange={(e) => setForm({ ...form, energy_price: e.target.value })} placeholder="0 = don't show cost" />
          </div>
          <div>
            <label className="f">Currency symbol</label>
            <input value={form.currency ?? ""} maxLength={4} onChange={(e) => setForm({ ...form, currency: e.target.value })} />
          </div>
        </div>
        <label className="switch" style={{ marginTop: 12 }}>
          <div><b>Check for firmware updates</b><span>Asks GitHub every 6 hours for the newest AxeForge, AxeOS and NerdQAxe releases and flags miners running an older one.</span></div>
          <input type="checkbox" className="tg" checked={form.fw_check !== "0"} onChange={(e) => put({ fw_check: e.target.checked ? "1" : "0" })} />
        </label>
        <div className="btns" style={{ marginTop: 14 }}>
          <button className="btn">Save</button>
        </div>
      </form>

      <div className="grid g2 mb">
        <div className="card">
          <h3>Database</h3>
          <div className="kv">
            <div>Miners</div><div>{overview?.fleet.total ?? "â€“"}</div>
            <div>Recent samples</div><div>{s ? s.db.samples.toLocaleString() : "â€“"}</div>
            <div>Hourly averages</div><div>{s ? s.db.hourly.toLocaleString() : "â€“"}</div>
            <div>Events</div><div>{s ? s.db.events.toLocaleString() : "â€“"}</div>
          </div>
          <p className="note">Everything is stored locally in one SQLite file. Full detail is kept for two days, hourly averages for a year.</p>
        </div>
        <div className="card">
          <h3>Backup</h3>
          <p className="meta" style={{ marginTop: 0 }}>Your miner list and settings as a JSON file. Importing adds miners you don't have yet.</p>
          <div className="btns">
            <button className="btn alt" onClick={exportData}><Download /> Export</button>
            <button className="btn alt" onClick={() => file.current?.click()}><Upload /> Import</button>
            <input ref={file} type="file" accept="application/json,.json" style={{ display: "none" }} onChange={(e) => e.target.files?.[0] && importData(e.target.files[0])} />
          </div>
        </div>
      </div>

      <div className="grid g2 mb">
        <div className="card">
          <h3>Home Assistant {ha.data && (ha.data.connected ? <span className="pill good">connected</span> : form.ha_enabled === "1" ? <span className="pill still bad">not connected</span> : null)}</h3>
          <p className="meta" style={{ marginTop: 0 }}>
            Every miner shows up in Home Assistant through MQTT discovery, with its numbers, health and firmware, and buttons to restart, back up, pick a power mode and
            update. AxeForge miners also get quiet hours and heater mode. Needs an MQTT broker, like the Mosquitto add-on.
          </p>
          <label className="switch" style={{ marginTop: 0 }}>
            <div><b>Send to Home Assistant</b><span>{ha.data?.connected ? `${ha.data.miners} miner${ha.data.miners === 1 ? "" : "s"}${ha.data.skipped ? `, ${ha.data.skipped} skipped (they talk to Home Assistant themselves)` : ""}` : ha.data?.error || "off"}</span></div>
            <input type="checkbox" className="tg" checked={form.ha_enabled === "1"} onChange={(e) => put({ ha_enabled: e.target.checked ? "1" : "0" })} />
          </label>
          <div className="row">
            <div style={{ gridColumn: "span 2" }}>
              <label className="f">MQTT broker</label>
              <input value={form.mqtt_host ?? ""} onChange={(e) => setForm({ ...form, mqtt_host: e.target.value })} placeholder="192.168.1.20 or homeassistant.local" />
            </div>
            <div>
              <label className="f">Port</label>
              <input value={form.mqtt_port ?? ""} onChange={(e) => setForm({ ...form, mqtt_port: e.target.value })} />
            </div>
          </div>
          <div className="row">
            <div>
              <label className="f">User</label>
              <input value={form.mqtt_user ?? ""} onChange={(e) => setForm({ ...form, mqtt_user: e.target.value })} autoComplete="off" />
            </div>
            <div>
              <label className="f">Password</label>
              <input type="password" value={form.mqtt_pass ?? ""} onChange={(e) => setForm({ ...form, mqtt_pass: e.target.value })} placeholder={form.mqtt_pass_set === "1" ? "saved" : ""} autoComplete="new-password" />
            </div>
            <div>
              <label className="f">Discovery prefix</label>
              <input value={form.ha_prefix ?? ""} onChange={(e) => setForm({ ...form, ha_prefix: e.target.value })} />
            </div>
          </div>
          <label className="switch">
            <div><b>Skip AxeForge miners with their own MQTT</b><span>AxeForge 1.5.1 and later can talk to Home Assistant by itself. This avoids having them twice.</span></div>
            <input type="checkbox" className="tg" checked={form.ha_skip_own !== "0"} onChange={(e) => put({ ha_skip_own: e.target.checked ? "1" : "0" })} />
          </label>
          <div className="btns" style={{ marginTop: 10 }}>
            <button className="btn" onClick={() => put({ mqtt_host: form.mqtt_host ?? "", mqtt_port: form.mqtt_port ?? "1883", mqtt_user: form.mqtt_user ?? "", mqtt_pass: form.mqtt_pass ?? "", ha_prefix: form.ha_prefix ?? "homeassistant" })}>Save</button>
          </div>
        </div>
        <div className="card">
          <h3>AxeMobile updates</h3>
          {fw.data?.app ? (
            <>
              <div className="big warn">{fw.data.app.tag}</div>
              <p className="meta">A new AxeMobile is out (you have {fw.data.version}). On Umbrel, update it from the app store; with Docker, pull the new image. <a href="#" onClick={(e) => { e.preventDefault(); openExternal(fw.data!.app!.url); }}>What's new</a></p>
            </>
          ) : (
            <p className="meta" style={{ marginTop: 0 }}>You're on {__APP_VERSION__}, the newest AxeMobile known. It checks GitHub every 6 hours along with miner firmware.</p>
          )}
        </div>
      </div>

      <div className="grid g2 mb">
        <div className="card">
          <h3>Web login</h3>
          <p className="meta" style={{ marginTop: 0 }}>
            {form.web_pass_set === "1"
              ? "This web UI asks for a password. Changing it logs out every other browser."
              : "Anyone who can reach this page can use it. On Umbrel that's already behind Umbrel's own login; set a password if you reach AxeMobile some other way (Docker, Tailscale, a port forward)."}
          </p>
          <div className="inline">
            <input type="password" value={pw} onChange={(e) => setPw(e.target.value)} placeholder={form.web_pass_set === "1" ? "new password" : "at least 8 characters"} autoComplete="new-password" />
            <button className="btn" disabled={pw.length < 8} onClick={async () => {
              try { await api("/password", { body: { password: pw } }); setPw(""); toast("Password set", "ok"); load(); } catch (e: any) { toast(e.message, "err"); }
            }}>{form.web_pass_set === "1" ? "Change" : "Set password"}</button>
            {form.web_pass_set === "1" && (
              <ConfirmButton className="btn alt" confirm="Remove the password?" onConfirm={async () => {
                try { await api("/password", { body: { password: "" } }); toast("Password removed", "ok"); load(); } catch (e: any) { toast(e.message, "err"); }
              }}>Remove</ConfirmButton>
            )}
          </div>
        </div>
        <div className="card">
          <h3>Prometheus</h3>
          <label className="switch" style={{ marginTop: 0 }}>
            <div><b>Metrics endpoint</b><span>Every miner's numbers in Prometheus format, for Grafana and friends.</span></div>
            <input type="checkbox" className="tg" checked={form.metrics !== "0"} onChange={(e) => put({ metrics: e.target.checked ? "1" : "0" })} />
          </label>
          <p className="note mono" style={{ userSelect: "all" }}>{window.location.origin}/metrics</p>
          <p className="note">Scrape it every 30 s or so. With a web password set, add the session cookie or scrape from inside your network on the server's own port.</p>
        </div>
      </div>

      <div className="grid g2">
        <div className="card">
          <h3>Fleet</h3>
          <p className="meta" style={{ marginTop: 0 }}>Sends a restart to every miner that is online right now.</p>
          <ConfirmButton confirm={`Restart ${overview?.fleet.online ?? 0} miners?`} onConfirm={restartAll} disabled={!overview?.fleet.online}><RotateCcw size={16} /> Restart all</ConfirmButton>
        </div>
        <div className="card">
          <h3>About</h3>
          <div className="kv">
            <div>Version</div><div>{__APP_VERSION__}</div>
            <div>Runs as</div><div>Web app (Umbrel)</div>
            <div>Firmware</div><div>AxeForge, AxeOS</div>
            <div>Source</div><div><a href="#" onClick={(e) => { e.preventDefault(); openExternal("https://github.com/IsSasoriDev/AxeMobile"); }}>github.com/IsSasoriDev/AxeMobile</a></div>
          </div>
        </div>
      </div>
    </>
  );
}
