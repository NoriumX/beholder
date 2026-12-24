use sha2::{Digest, Sha256};
use std::fmt::Write;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

pub fn is_device_key(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn generate_device_key() -> Option<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(hex(&bytes))
}

pub fn device_id(device_key: &str) -> String {
    hex(&Sha256::digest(device_key.as_bytes()))[..12].to_string()
}

pub fn pairing_code(device_key: &str, share_id: &str) -> String {
    let digest = Sha256::digest(format!("{device_key}:{share_id}").as_bytes());
    let number = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    format!("{:06}", number % 1_000_000)
}

pub fn mask_device_key(device_key: &str) -> String {
    let tail = &device_key[device_key.len().saturating_sub(4)..];
    format!("\u{2026}{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn the_reference_vector_gives_the_documented_device_id_and_code() {
        assert_eq!(device_id(KEY), "ffe054fe7ae0");
        assert_eq!(pairing_code(KEY, "share-test"), "457789");
    }

    #[test]
    fn the_code_is_six_digits_padded_and_depends_on_both_inputs() {
        let code = pairing_code(KEY, "share-test");
        assert_eq!(code.len(), 6);
        assert!(code.bytes().all(|b| b.is_ascii_digit()));
        assert_ne!(code, pairing_code(KEY, "other-share"));
        assert_ne!(code, pairing_code(&KEY.replace('a', "b"), "share-test"));
        let padded = (0..400)
            .map(|n| pairing_code(KEY, &format!("s{n}")))
            .any(|c| c.starts_with('0'));
        assert!(padded);
    }

    #[test]
    fn generated_keys_are_64_lowercase_hex_and_differ() {
        let first = generate_device_key().unwrap();
        let second = generate_device_key().unwrap();
        assert!(is_device_key(&first), "{}", first.len());
        assert_ne!(first, second);
        assert!(!is_device_key(&first.to_uppercase()));
        assert!(!is_device_key(&first[1..]));
    }

    #[test]
    fn masking_shows_only_the_tail() {
        assert_eq!(mask_device_key(KEY), "\u{2026}aaaa");
    }
}
