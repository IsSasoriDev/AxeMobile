import { test } from "node:test";
import assert from "node:assert/strict";
import { headerDifficulty, headerTime, verifyProof, sha256d } from "../lib/verify.js";
import { cleanName, weekKey } from "../lib/http.js";

// block 125552, the worked example from the Bitcoin wiki
const H =
  "01000000" +
  "81cd02ab7e569e8bcd9317e2fe99f2de44d49ab2b8851ba4a308000000000000" +
  "e320b6c2fffc8d750423db8b1eb942ae710e951ed797f7affc8892b0f1fc122b" +
  "c7f5d74d" +
  "f2b9441a" +
  "42a14695";

test("hash and difficulty of a real block", () => {
  const hash = Buffer.from(sha256d(Buffer.from(H, "hex"))).reverse().toString("hex");
  assert.equal(hash, "00000000000000001e8d6829a8a21adc5d38d0a473b144b6765798e61f98bd1d");
  const d = headerDifficulty(H);
  // 0xffff * 2^208 / 0x1e8d6829 * 2^168 = 3.599e10
  assert.ok(d > 3.598e10 && d < 3.6e10, String(d));
  assert.equal(headerTime(H), 1305998791);
});

test("proofs", () => {
  const then = 1305998791;
  assert.ok(verifyProof({ header: H, diff: 3.5e10 }, then + 100) > 3.5e10);
  // claiming more than the header gives is refused
  assert.equal(verifyProof({ header: H, diff: 4e10 }, then + 100), null);
  // too old to count
  assert.equal(verifyProof({ header: H, diff: 1 }, then + 90 * 86400), null);
  assert.equal(verifyProof({ header: "zz" }, then), null);
  assert.equal(verifyProof(null, then), null);
});

test("names and weeks", () => {
  assert.equal(cleanName("  <b>Sasori</b> https://spam.example "), "bSasori/b");
  assert.equal(cleanName(""), "Anonymous miner");
  assert.equal(cleanName("x".repeat(40)).length, 24);
  assert.equal(weekKey(new Date(Date.UTC(2026, 10, 28))), "2026-W48");
  assert.equal(weekKey(new Date(Date.UTC(2027, 0, 1))), "2026-W53");
});
