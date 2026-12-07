use base64::{engine::general_purpose::STANDARD, Engine};
use ring::digest;

pub(crate) fn parse_version(input: &str) -> Option<[u16; 3]> {
    let mut out = [0; 3];
    let mut parts = input.split('.');
    for value in &mut out {
        let p = parts.next()?;
        if p.is_empty()
            || p.len() > 4
            || p.len() > 1 && p.starts_with('0')
            || !p.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *value = p.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

pub(crate) fn b64(input: &str, limit: usize) -> Option<Vec<u8>> {
    if input.len() > limit.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(input).ok()?;
    (bytes.len() <= limit && STANDARD.encode(&bytes) == input).then_some(bytes)
}

pub(crate) fn hex_digest(raw: &[u8]) -> String {
    digest::digest(&digest::SHA256, raw)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn label_ok(label: &str, max: usize) -> bool {
    !label.trim().is_empty() && label.encode_utf16().count() <= max &&
        !label.chars().any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}
