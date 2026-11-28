// POST /api/submit (Bearer id.token) {name, country, hashrate, best, miners, blocks, proof?}
//
// Numbers are capped to what a home fleet can plausibly do. `best` is only
// trusted as far as the install has claimed it; `verified_best` only from a
// share header the server hashes itself (sent by AxePool).
import { db, limited } from "../lib/db.js";
import { auth, body, cleanName, num, send, weekKey } from "../lib/http.js";
import { verifyProof } from "../lib/verify.js";

export default async function handler(req, res) {
  if (req.method === "OPTIONS") return send(res, 204, {});
  if (req.method !== "POST") return send(res, 405, { error: "POST only" });
  try {
    const d = await db();
    const me = await auth(req, d);
    if (!me) return send(res, 401, { error: "unknown install" });
    if (await limited(d, `sub:${me._id}`, 12)) return send(res, 429, { error: "too often" });
    const b = await body(req);
    const best = num(b.best, 1e15);
    const verified = verifyProof(b.proof);
    const wk = weekKey();
    const weekBest = Math.max(me.week?.key === wk ? me.week.best : 0, verified ?? 0);
    const set = {
      name: cleanName(b.name ?? me.name),
      country: typeof b.country === "string" ? b.country.slice(0, 2).toUpperCase() : me.country || "",
      hashrate: num(b.hashrate, 1e7),
      miners: Math.round(num(b.miners, 1000)),
      blocks: Math.round(num(b.blocks, 1000)),
      best: Math.max(me.best || 0, best),
      verified_best: Math.max(me.verified_best || 0, verified ?? 0),
      week: { key: wk, best: weekBest },
      updated: new Date(),
    };
    await d.collection("installs").updateOne({ _id: me._id }, { $set: set });
    send(res, 200, { ok: true, verified: verified ?? null });
  } catch (e) {
    send(res, 500, { error: e.message });
  }
}
