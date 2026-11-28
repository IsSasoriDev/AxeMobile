// DELETE /api/me (Bearer id.token): leave the leaderboard; the entry is removed.
import { db } from "../lib/db.js";
import { auth, send } from "../lib/http.js";

export default async function handler(req, res) {
  if (req.method === "OPTIONS") return send(res, 204, {});
  if (req.method !== "DELETE") return send(res, 405, { error: "DELETE only" });
  try {
    const d = await db();
    const me = await auth(req, d);
    if (!me) return send(res, 401, { error: "unknown install" });
    await d.collection("installs").deleteOne({ _id: me._id });
    send(res, 200, { ok: true });
  } catch (e) {
    send(res, 500, { error: e.message });
  }
}
