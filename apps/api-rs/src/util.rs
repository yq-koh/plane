//! Small standard-library-only helpers: UUIDv4 generation, RFC 3339 timestamp
//! formatting, Django-compatible slugify, and percent-decoding.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// A tiny xorshift64* PRNG seeded from the clock plus a process-wide counter.
/// Good enough to produce unique, well-distributed UUIDs for this service; it
/// is not a cryptographic generator.
fn next_random_u64() -> u64 {
    static STATE: AtomicU64 = AtomicU64::new(0);
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    // Lazily seed from the wall clock on first use.
    let mut s = STATE.load(Ordering::Relaxed);
    if s == 0 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e3779b97f4a7c15);
        s = if nanos == 0 {
            0x9e3779b97f4a7c15
        } else {
            nanos
        };
        STATE.store(s, Ordering::Relaxed);
    }

    // Mix in a monotonic counter so concurrent callers cannot collide even if
    // they read the same STATE snapshot.
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut x = s ^ c.wrapping_mul(0x9e3779b97f4a7c15);
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    let out = x.wrapping_mul(0x2545F4914F6CDD1D);
    STATE.store(x, Ordering::Relaxed);
    out
}

/// Generate a random (version 4) UUID string in canonical 8-4-4-4-12 form.
pub fn uuid_v4() -> String {
    let hi = next_random_u64();
    let lo = next_random_u64();
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&hi.to_be_bytes());
    bytes[8..].copy_from_slice(&lo.to_be_bytes());

    // Set the version (4) and variant (RFC 4122) bits.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let h = |b: u8| {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        [HEX[(b >> 4) as usize], HEX[(b & 0xf) as usize]]
    };

    let mut s = String::with_capacity(36);
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        let [a, c] = h(*b);
        s.push(a as char);
        s.push(c as char);
    }
    s
}

/// Current UTC timestamp formatted like Django REST Framework's default
/// datetime output: `YYYY-MM-DDTHH:MM:SS.ffffffZ`.
pub fn now_iso8601() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format_iso8601(now.as_secs(), now.subsec_micros())
}

/// Format a unix timestamp (seconds since epoch, plus microseconds) as an
/// RFC 3339 / ISO 8601 UTC string with microsecond precision.
pub fn format_iso8601(secs: u64, micros: u32) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}Z",
        year, month, day, hour, minute, second, micros
    )
}

/// Convert a count of days since the unix epoch to a (year, month, day) tuple
/// using Howard Hinnant's well-known civil-date algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Django-compatible slugify: lowercase, strip to ASCII alphanumerics, and
/// collapse runs of whitespace/hyphens into single hyphens.
pub fn slugify(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut prev_dash = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        // All other characters are dropped, matching Django's behaviour.
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Decode `application/x-www-form-urlencoded` style percent-encoding used in
/// query strings, including `+` as space.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hi = hex_val(bytes[i + 1]);
                let lo = hex_val(bytes[i + 2]);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push((h << 4) | l);
                    i += 3;
                    continue;
                }
                out.push(bytes[i]);
                i += 1;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_has_canonical_shape_and_version() {
        let id = uuid_v4();
        assert_eq!(id.len(), 36);
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            vec![8, 4, 4, 4, 12]
        );
        // Version nibble.
        assert_eq!(&id[14..15], "4");
        // Variant nibble is one of 8, 9, a, b.
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
    }

    #[test]
    fn uuids_are_unique() {
        let a = uuid_v4();
        let b = uuid_v4();
        assert_ne!(a, b);
    }

    #[test]
    fn iso8601_epoch_is_formatted() {
        assert_eq!(format_iso8601(0, 0), "1970-01-01T00:00:00.000000Z");
        // 2026-06-12T00:00:00Z == 1781222400 seconds.
        assert_eq!(
            format_iso8601(1_781_222_400, 0),
            "2026-06-12T00:00:00.000000Z"
        );
        // Microseconds and time-of-day are preserved.
        assert_eq!(
            format_iso8601(1_781_222_400 + 3_661, 123_456),
            "2026-06-12T01:01:01.123456Z"
        );
    }

    #[test]
    fn slugify_matches_django_style() {
        assert_eq!(slugify("In Progress"), "in-progress");
        assert_eq!(slugify("  Hello   World!! "), "hello-world");
        assert_eq!(slugify("snake_case mix"), "snake-case-mix");
        // Non-ASCII characters are dropped (this is a deliberate simplification
        // of Django's unicode-to-ASCII transliteration).
        assert_eq!(slugify("Café Déjà"), "caf-dj");
    }

    #[test]
    fn percent_decode_handles_escapes_and_plus() {
        assert_eq!(percent_decode("a%2Cb"), "a,b");
        assert_eq!(percent_decode("a+b"), "a b");
        assert_eq!(percent_decode("plain"), "plain");
    }
}
