import { createHash, randomBytes } from "node:crypto";

export const hashToken = (t) => createHash("sha256").update(String(t)).digest("hex");
export const newToken = () => randomBytes(24).toString("hex");
export const newId = () => randomBytes(9).toString("base64url");

export function send(res, status, body, cache = "no-store") {
  res.setHeader("Content-Type", "application/json");
  res.setHeader("Cache-Control", cache);
  res.setHeader("Access-Control-Allow-Origin", "*");
  res.setHeader("Access-Control-Allow-Headers", "Content-Type, Authorization");
  res.setHeader("Access-Control-Allow-Methods", "GET, POST, DELETE, OPTIONS");
  res.status(status).send(JSON.stringify(body));
}

export function ip(req) {
  return String(req.headers["x-forwarded-for"] || req.socket?.remoteAddress || "?").split(",")[0].trim();
}

export async function body(req) {
  if (req.body && typeof req.body === "object") return req.body;
  if (typeof req.body === "string") {
    try {
      return JSON.parse(req.body);
    } catch {
      return {};
    }
  }
  return {};
}

/** Display names: 1-24 printable characters, no links. */
export function cleanName(s) {
  const n = String(s ?? "")
    .replace(/[\u0000-\u001f\u007f<>]/g, "")
    .replace(/https?:\/\/\S+/gi, "")
    .trim()
    .slice(0, 24);
  return n || "Anonymous miner";
}

export const num = (v, max) => (typeof v === "number" && isFinite(v) && v >= 0 ? Math.min(v, max) : 0);

/** ISO-ish week key, e.g. "2026-W48", so weekly boards reset on Monday. */
export function weekKey(d = new Date()) {
  const t = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()));
  const day = t.getUTCDay() || 7;
  t.setUTCDate(t.getUTCDate() + 4 - day);
  const y = t.getUTCFullYear();
  const w = Math.ceil(((t - Date.UTC(y, 0, 1)) / 86400000 + 1) / 7);
  return `${y}-W${String(w).padStart(2, "0")}`;
}

/** The caller's install, from "Authorization: Bearer <id>.<token>". */
export async function auth(req, d) {
  const h = String(req.headers.authorization || "");
  const m = h.match(/^Bearer ([A-Za-z0-9_-]+)\.([0-9a-f]{48})$/);
  if (!m) return null;
  const doc = await d.collection("installs").findOne({ _id: m[1] });
  return doc && doc.token_hash === hashToken(m[2]) ? doc : null;
}
