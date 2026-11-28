# AxeMobile leaderboard

The shared leaderboard AxeMobile installs can join. It's four small serverless functions on Vercel in front of a MongoDB Atlas database, both on their free tiers.

| Route | What it does |
|---|---|
| `POST /api/register` | Signs an install up. Returns an id and a secret token; only a hash of the token is stored. |
| `POST /api/submit` | `Authorization: Bearer <id>.<token>`. Name, country, hashrate, best share, miners, blocks, and optionally a share proof. |
| `GET /api/top?board=verified\|week\|best\|hashrate` | The top 50, plus your own rank with `&me=<id>`. Cached for a minute at the edge. |
| `DELETE /api/me` | Leaves the leaderboard and deletes the entry. |

## Verified shares

A share is checked from its 80-byte block header: the server hashes the header itself, so the difficulty can't be made up. AxePool keeps the header of every worker's best share, and AxeMobile sends the best one along with each update. Headers older than 60 days don't count, so famous old blocks can't be replayed. The "Claimed best" board shows what installs report without proof, and is labelled that way.

Numbers are capped (1000 miners, 10 PH/s, difficulty 1e15). Sign-ups are limited to 5 per IP per hour and updates to 12 per install per hour.

## Deploying

1. **MongoDB Atlas:** create a free M0 cluster at mongodb.com/atlas. Under *Database Access*, add a user with read/write access. Under *Network Access*, allow `0.0.0.0/0` (Vercel's addresses change). Copy the connection string (`mongodb+srv://user:pass@cluster…/`).
2. **Vercel:** import this repository at vercel.com/new and set *Root Directory* to `leaderboard`. Add the environment variable `MONGODB_URI` with the connection string (optionally `MONGODB_DB`; the default is `axemobile`). Deploy.
3. **Project name:** name the Vercel project `axemobile-leaderboard`, so it's served at `https://axemobile-leaderboard.vercel.app`, the address AxeMobile uses by default. With another name or a custom domain, set it in AxeMobile under the `lb_url` setting.

The indexes are created on the first request.

## Locally

```bash
npm install
npm install --no-save mongodb-memory-server
node dev-server.mjs
```

That serves the same routes on http://localhost:3900 with a throwaway in-memory database. Run the tests with `npm test`.
