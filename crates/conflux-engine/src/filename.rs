use std::path::{Path, PathBuf};

use url::Url;

const MAX_NAME: usize = 180;

pub fn sanitize_filename(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('.');
    let mut out = String::new();
    for ch in trimmed.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else {
            out.push(ch);
        }
        if out.len() >= MAX_NAME {
            break;
        }
    }
    let out = out.trim().trim_matches('.').to_string();
    if out.is_empty() || out == "." || out == ".." {
        "download".into()
    } else {
        out
    }
}

pub fn filename_from_url(url: &Url) -> String {
    let last = url
        .path_segments()
        .and_then(|mut s| s.rfind(|p| !p.is_empty()))
        .unwrap_or("download");
    sanitize_filename(&percent_decode(last))
}

pub fn filename_from_disposition(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    if let Some(idx) = lower.find("filename*=") {
        let rest = &value[idx + 10..];
        let token = rest.split(';').next()?.trim().trim_matches('"');
        let encoded = token.split("''").nth(1).unwrap_or(token);
        return Some(sanitize_filename(&percent_decode(encoded)));
    }
    if let Some(idx) = lower.find("filename=") {
        let rest = &value[idx + 9..];
        let token = rest.split(';').next()?.trim().trim_matches('"');
        return Some(sanitize_filename(token));
    }
    None
}

pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for i in 1..10_000 {
        let next = dir.join(format!("{stem} ({i}){ext}"));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}-{}", uuid::Uuid::new_v4()))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(b: u8) -> Option<u8> {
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
    fn strips_traversal() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(sanitize_filename(".."), "download");
        assert!(!sanitize_filename("a/b").contains('/'));
    }
}
