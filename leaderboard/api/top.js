// GET /api/top?board=verified|best|hashrate|week&limit=50&me=<id>
import { db } from "../lib/db.js";
import { send, weekKey } from "../lib/http.js";

const BOARDS = {
  // shares checked by the server from their block header
  verified: { field: "verified_best", filter: { verified_best: { $gt: 0 } } },
  // what each install says its fleet's best share is
  best: { field: "best", filter: { best: { $gt: 0 } } },
  // live hashrate, only installs heard from in the last day
  hashrate: { field: "hashrate", filter: () => ({ hashrate: { $gt: 0 }, updated: { $gte: new Date(Date.now() - 86400 * 1000) } }) },
  // best verified share this week (Monday to Sunday, UTC)
  week: { field: "week.best", filter: () => ({ "week.key": weekKey(), "week.best": { $gt: 0 } }) },
};

const row = (x, rank) => ({
  rank,
  id: x._id,
  name: x.name,
  country: x.country || "",
  best: x.best || 0,
  verified_best: x.verified_best || 0,
  week_best: x.week?.key === weekKey() ? x.week.best : 0,
  hashrate: x.hashrate || 0,
  miners: x.miners || 0,
  blocks: x.blocks || 0,
  updated: x.updated,
});

export default async function handler(req, res) {
  if (req.method === "OPTIONS") return send(res, 204, {});
  if (req.method !== "GET") return send(res, 405, { error: "GET only" });
  try {
    const d = await db();
    const b = BOARDS[req.query.board] || BOARDS.verified;
    const filter = typeof b.filter === "function" ? b.filter() : b.filter;
    const limit = Math.min(Math.max(parseInt(req.query.limit, 10) || 50, 1), 100);
    const col = d.collection("installs");
    const proj = { token_hash: 0 };
    const list = await col.find(filter, { projection: proj }).sort({ [b.field]: -1 }).limit(limit).toArray();
    const out = { board: req.query.board || "verified", entries: list.map((x, i) => row(x, i + 1)), total: await col.countDocuments(filter) };
    if (req.query.me) {
      const mine = await col.findOne({ _id: String(req.query.me) }, { projection: proj });
      if (mine) {
        const v = b.field.split(".").reduce((o, k) => (o ? o[k] : undefined), mine) || 0;
        const ahead = v > 0 ? await col.countDocuments({ ...filter, [b.field]: { $gt: v } }) : null;
        out.me = { ...row(mine, ahead === null ? null : ahead + 1) };
      }
    }
    send(res, 200, out, "public, s-maxage=60, stale-while-revalidate=300");
  } catch (e) {
    send(res, 500, { error: e.message });
  }
}
