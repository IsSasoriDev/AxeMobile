//! Optional password for the web UI. The password is kept as a salted,
//! stretched SHA-256 hash; a login hands out a random session cookie that
//! lives until AxeMobile restarts or you log out.

use sha2::{Digest, Sha256};

pub const COOKIE: &str = "axe_session";
const ROUNDS: u32 = 120_000;

fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::getrandom(&mut b).expect("random bytes");
    hex::encode(b)
}

fn stretch(salt: &str, pass: &str) -> String {
    let mut h = Sha256::digest(format!("{salt}:{pass}").as_bytes()).to_vec();
    for _ in 0..ROUNDS {
        let mut d = Sha256::new();
        d.update(salt.as_bytes());
        d.update(&h);
        h = d.finalize().to_vec();
    }
    hex::encode(h)
}

/// "salt$hash" for storing.
pub fn hash(pass: &str) -> String {
    let salt = random_hex(16);
    format!("{salt}${}", stretch(&salt, pass))
}

pub fn verify(stored: &str, pass: &str) -> bool {
    let Some((salt, want)) = stored.split_once('$') else { return false };
    let got = stretch(salt, pass);
    // compare every byte so the time doesn't depend on where they differ
    got.len() == want.len() && got.bytes().zip(want.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

pub fn new_session() -> String {
    random_hex(32)
}

/// The session cookie's value from a Cookie header.
pub fn cookie(header: &str) -> Option<String> {
    header.split(';').map(str::trim).find_map(|kv| kv.strip_prefix(&format!("{COOKIE}="))).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords() {
        let h = hash("hunter2");
        assert!(verify(&h, "hunter2"));
        assert!(!verify(&h, "hunter3"));
        assert!(!verify("junk", "hunter2"));
        assert_ne!(hash("same"), hash("same"));
        assert_eq!(cookie("a=1; axe_session=abc; b=2").as_deref(), Some("abc"));
        assert_eq!(cookie("a=1"), None);
    }
}
