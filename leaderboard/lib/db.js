// One MongoDB client per warm serverless instance.
import { MongoClient } from "mongodb";

let client;
let ready;

export async function db() {
  if (!process.env.MONGODB_URI) throw new Error("MONGODB_URI is not set");
  if (!client) {
    client = new MongoClient(process.env.MONGODB_URI, { maxPoolSize: 5 });
    ready = client.connect().then(async (c) => {
      const d = c.db(process.env.MONGODB_DB || "axemobile");
      await Promise.all([
        d.collection("installs").createIndex({ best: -1 }),
        d.collection("installs").createIndex({ verified_best: -1 }),
        d.collection("installs").createIndex({ hashrate: -1, updated: -1 }),
        d.collection("installs").createIndex({ "week.key": 1, "week.best": -1 }),
        // rate limits clean themselves up after an hour
        d.collection("hits").createIndex({ at: 1 }, { expireAfterSeconds: 3600 }),
      ]);
      return d;
    });
  }
  return ready;
}

/** At most `max` calls per hour per key (IP or install). */
export async function limited(d, key, max) {
  const since = new Date(Date.now() - 3600 * 1000);
  const n = await d.collection("hits").countDocuments({ key, at: { $gte: since } });
  if (n >= max) return true;
  await d.collection("hits").insertOne({ key, at: new Date() });
  return false;
}
