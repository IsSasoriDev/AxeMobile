// Share proofs: an 80-byte block header is all it takes to check a share's
// difficulty, because the difficulty is just how small its double SHA-256 is.
import { createHash } from "node:crypto";

const DIFF1 = 0xffffn * 2n ** 208n;

export function sha256d(buf) {
  return createHash("sha256").update(createHash("sha256").update(buf).digest()).digest();
}

/** Difficulty of an 80-byte header given as 160 hex characters, or null. */
export function headerDifficulty(hex) {
  if (typeof hex !== "string" || !/^[0-9a-fA-F]{160}$/.test(hex)) return null;
  const hash = sha256d(Buffer.from(hex, "hex"));
  // the hash is a little-endian 256-bit number
  const n = BigInt("0x" + Buffer.from(hash).reverse().toString("hex"));
  if (n === 0n) return null;
  // twelve decimals, so even tiny test shares come out above zero
  return Number((DIFF1 * 10n ** 12n) / n) / 1e12;
}

/** The header's own timestamp (seconds), bytes 68..72 little-endian. */
export function headerTime(hex) {
  return Buffer.from(hex, "hex").readUInt32LE(68);
}

/**
 * Checks a proof: the header must hash to at least the claimed difficulty
 * (within rounding) and be from the last 60 days, so old famous blocks can't
 * be replayed. Returns the verified difficulty or null.
 */
export function verifyProof(proof, nowSecs = Math.floor(Date.now() / 1000)) {
  if (!proof || typeof proof !== "object") return null;
  const d = headerDifficulty(proof.header);
  if (d === null) return null;
  const t = headerTime(proof.header);
  if (t > nowSecs + 7200 || t < nowSecs - 60 * 86400) return null;
  if (typeof proof.diff === "number" && d < proof.diff * 0.999) return null;
  return d;
}
