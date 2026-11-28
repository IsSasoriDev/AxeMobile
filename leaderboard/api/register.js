// POST /api/register {name} -> {id, token}. One entry per AxeMobile install.
import { db, limited } from "../lib/db.js";
import { body, cleanName, hashToken, ip, newId, newToken, send } from "../lib/http.js";

export default async function handler(req, res) {
  if (req.method === "OPTIONS") return send(res, 204, {});
  if (req.method !== "POST") return send(res, 405, { error: "POST only" });
  try {
    const d = await db();
    if (await limited(d, `reg:${ip(req)}`, 5)) return send(res, 429, { error: "too many sign-ups from here, try again later" });
    const b = await body(req);
    const id = newId();
    const token = newToken();
    await d.collection("installs").insertOne({
      _id: id,
      token_hash: hashToken(token),
      name: cleanName(b.name),
      country: typeof b.country === "string" ? b.country.slice(0, 2).toUpperCase() : "",
      best: 0,
      verified_best: 0,
      hashrate: 0,
      miners: 0,
      blocks: 0,
      created: new Date(),
      updated: new Date(),
    });
    send(res, 200, { id, token });
  } catch (e) {
    send(res, 500, { error: e.message });
  }
}
