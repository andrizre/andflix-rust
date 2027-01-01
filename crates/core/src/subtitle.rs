use regex::Regex;

pub fn srt_to_vtt(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}');
    let re = Regex::new(r"(\d{2}:\d{2}:\d{2}),(\d{3})").unwrap();
    format!("WEBVTT\n\n{}\n", re.replace_all(text, "$1.$2").trim())
}

pub fn convert(raw: &[u8]) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(raw).into_owned();
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with("WEBVTT") {
        return Some(text.into_bytes());
    }
    if text.contains("[Script Info]") {
        return None; // ASS/SSA tidak didukung
    }
    let re = Regex::new(r"\d{2}:\d{2}:\d{2},\d{3}").unwrap();
    if re.is_match(&text) {
        return Some(srt_to_vtt(&text).into_bytes());
    }
    None
}

pub const SUB_ALLOW: [&str; 6] = [
    ".netpop.app",
    ".aoneroom.com",
    ".hakunaymatata.com",
    ".loklok.fun",
    ".chhhn.com",
    ".despseek.com",
];

pub fn host_allowed(url: &str) -> bool {
    match url::Url::parse(url) {
        Ok(u) => {
            u.scheme() == "https"
                && u.host_str()
                    .map(|h| SUB_ALLOW.iter().any(|suf| h.ends_with(suf)))
                    .unwrap_or(false)
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn srt_convert() {
        let vtt = super::srt_to_vtt("1\n00:00:01,500 --> 00:00:03,000\nHalo\n");
        assert!(vtt.starts_with("WEBVTT"));
        assert!(vtt.contains("00:00:01.500"));
    }
}
