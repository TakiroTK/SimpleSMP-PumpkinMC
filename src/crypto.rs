use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use sha1::Sha1;
use sha2::Sha256;
use std::time::{SystemTime, UNIX_EPOCH};

type HmacSha1 = Hmac<Sha1>;
type HmacSha256 = Hmac<Sha256>;

const PBKDF2_ITERS: u32 = 30_000;
const MAX_ITERS: u32 = 500_000;

pub fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| format!("CSPRNG erro: {e}"))?;
    Ok(buf)
}

pub fn random_hex<const N: usize>() -> String {
    match random_bytes::<N>() {
        Ok(b) => to_hex(&b),
        Err(_) => {
            let ns = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("{ns:032x}")
        }
    }
}

pub fn recovery_code() -> String {
    let raw = random_hex::<4>().to_ascii_uppercase();
    format!("SMP-{}-{}", &raw[0..4], &raw[4..8])
}

pub fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for i in (0..bytes.len()).step_by(2) {
        let hi = hex_nibble(bytes[i])?;
        let lo = hex_nibble(bytes[i + 1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn eq_const_time(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn hash_secret(secret: &str) -> Result<String, String> {
    let salt = random_bytes::<16>()?;
    let mut dk = [0u8; 32];
    pbkdf2_hmac::<Sha256>(secret.as_bytes(), &salt, PBKDF2_ITERS, &mut dk);
    Ok(format!("pbkdf2${PBKDF2_ITERS}${}${}", to_hex(&salt), to_hex(&dk)))
}

pub fn verify_secret(secret: &str, stored: &str) -> bool {
    let mut parts = stored.split('$');
    let Some("pbkdf2") = parts.next() else { return false; };
    let (Some(it_s), Some(s_hex), Some(h_hex)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    let Ok(iters) = it_s.parse::<u32>() else { return false; };
    if iters == 0 || iters > MAX_ITERS {
        return false;
    }
    let (Some(salt), Some(expected)) = (from_hex(s_hex), from_hex(h_hex)) else {
        return false;
    };
    if expected.len() != 32 {
        return false;
    }
    let mut dk = [0u8; 32];
    pbkdf2_hmac::<Sha256>(secret.as_bytes(), &salt, iters, &mut dk);
    eq_const_time(&dk, &expected)
}

pub fn hmac_hex(key: &str, msg: &str) -> String {
    let Ok(mut mac) = HmacSha256::new_from_slice(key.as_bytes()) else {
        return String::new();
    };
    mac.update(msg.as_bytes());
    to_hex(&mac.finalize().into_bytes())
}

pub fn event_pass(secret: &str, label: &str) -> String {
    let digest = hmac_hex(secret, &label.to_ascii_lowercase());
    let short: String = digest.chars().take(8).collect();
    format!("SMP-{}", short.to_ascii_uppercase())
}

pub fn verify_totp(secret: &[u8], code: &str) -> bool {
    let t = code.trim();
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let step = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        / 30;
    for d in [-1i64, 0, 1] {
        let ctr = (step as i64 + d).max(0) as u64;
        if let Some(exp) = totp_step(secret, ctr)
            && eq_const_time(exp.as_bytes(), t.as_bytes())
        {
            return true;
        }
    }
    false
}

fn totp_step(secret: &[u8], ctr: u64) -> Option<String> {
    let mut mac = HmacSha1::new_from_slice(secret).ok()?;
    mac.update(&ctr.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let off = (h[19] & 0x0f) as usize;
    let bin = ((h[off] as u32 & 0x7f) << 24)
        | ((h[off + 1] as u32) << 16)
        | ((h[off + 2] as u32) << 8)
        | (h[off + 3] as u32);
    Some(format!("{:06}", bin % 1_000_000))
}
