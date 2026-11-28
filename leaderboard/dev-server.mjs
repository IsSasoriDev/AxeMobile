// Runs the Vercel functions as a plain Node server, for trying the
// leaderboard locally:  MONGODB_URI=... node dev-server.mjs  (port 3900)
// With no MONGODB_URI it starts a throwaway in-memory MongoDB, if
// mongodb-memory-server is installed (npm i --no-save mongodb-memory-server).
import http from "node:http";
import { pathToFileURL, fileURLToPath } from "node:url";
import path from "node:path";

const here = path.dirname(fileURLToPath(import.meta.url));
if (!process.env.MONGODB_URI) {
  const { MongoMemoryServer } = await import("mongodb-memory-server");
  const m = await MongoMemoryServer.create();
  process.env.MONGODB_URI = m.getUri();
  console.log("in-memory MongoDB at", process.env.MONGODB_URI);
}
const handlers = {};
for (const n of ["register", "submit", "top", "me"]) handlers[n] = (await import(pathToFileURL(path.join(here, "api", `${n}.js`)).href)).default;

http
  .createServer(async (req, res) => {
    const url = new URL(req.url, "http://localhost");
    const name = url.pathname.replace(/^\/api\//, "");
    const h = handlers[name];
    if (!h) {
      res.writeHead(404).end("{}");
      return;
    }
    let raw = "";
    for await (const c of req) raw += c;
    req.query = Object.fromEntries(url.searchParams);
    req.body = raw ? (() => { try { return JSON.parse(raw); } catch { return {}; } })() : {};
    res.status = (c) => { res.statusCode = c; return res; };
    res.send = (s) => res.end(s);
    await h(req, res);
  })
  .listen(Number(process.env.PORT || 3900), () => console.log("leaderboard on http://localhost:" + (process.env.PORT || 3900)));
