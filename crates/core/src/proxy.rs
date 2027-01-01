//! Proxy media lokal: menulis ulang manifest DASH / playlist HLS agar segmen
//! berheader khusus (MovieBox) dan auth_key per-file (LokLok) bisa diputar
//! player native. Port logika rewrite dari server.py Andflix.
use crate::http;
use crate::model::{PlayInfo, StreamKind, Subtitle};
use regex::Regex;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Mutex, OnceLock};

#[derive(Clone)]
struct TokenEntry {
    base: String,
    headers: HashMap<String, String>,
    manifest_url: Option<String>,
    playlist_url: Option<String>,
}

fn registry() -> &'static Mutex<HashMap<String, TokenEntry>> {
    static REG: OnceLock<Mutex<HashMap<String, TokenEntry>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}
fn sub_registry() -> &'static Mutex<HashMap<String, String>> {
    static REG: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

fn new_token() -> String {
    use rand::RngCore;
    let mut rnd = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut rnd);
    rnd.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn dir_base(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(mut u) => {
            let path = u.path().to_string();
            let dir = match path.rfind('/') {
                Some(i) => path[..=i].to_string(),
                None => "/".into(),
            };
            u.set_path(&dir);
            u.set_query(None);
            u.set_fragment(None);
            u.to_string()
        }
        Err(_) => url.to_string(),
    }
}

fn tokenize_url(abs_url: &str, headers: &HashMap<String, String>, port: u16) -> String {
    let base = dir_base(abs_url);
    let suffix = match (url::Url::parse(abs_url), url::Url::parse(&base)) {
        (Ok(u), Ok(b)) => {
            let mut s = u.path()[b.path().len()..].to_string();
            if let Some(q) = u.query() {
                s.push('?');
                s.push_str(q);
            }
            s
        }
        _ => abs_url.to_string(),
    };
    let tid = new_token();
    registry().lock().unwrap().insert(
        tid.clone(),
        TokenEntry { base, headers: headers.clone(), manifest_url: None, playlist_url: None },
    );
    format!("http://127.0.0.1:{port}/mseg/{tid}/{}", suffix.trim_start_matches('/'))
}

fn resolve(base_url: &str, ref_: &str) -> String {
    match url::Url::parse(base_url).and_then(|b| b.join(ref_)) {
        Ok(u) => u.to_string(),
        Err(_) => ref_.to_string(),
    }
}

pub fn rewrite_dash(xml: &str, manifest_url: &str, token: &str, headers: &HashMap<String, String>, port: u16) -> String {
    let re_base = Regex::new(r"(?s)<BaseURL[^>]*>.*?</BaseURL>").unwrap();
    let xml = re_base.replace_all(xml, "");
    let re_base2 = Regex::new(r"<BaseURL[^>]*/>").unwrap();
    let xml = re_base2.replace_all(&xml, "");
    let tpl_proxy = |val: &str| -> String {
        if val.starts_with("http://") || val.starts_with("https://") {
            tokenize_url(val, headers, port)
        } else {
            format!("http://127.0.0.1:{port}/mseg/{token}/{}", val.trim_start_matches('/'))
        }
    };
    let re_tpl = Regex::new(r"<SegmentTemplate[^>]*(?:/>|>)").unwrap();
    let xml = re_tpl.replace_all(&xml, |caps: &regex::Captures| {
        let mut tag = caps[0].to_string();
        for attr in ["media", "initialization"] {
            let re_attr = Regex::new(&format!(r#"(\b{attr}=")([^"]+)(")"#)).unwrap();
            tag = re_attr
                .replace_all(&tag, |c: &regex::Captures| format!("{}{}{}", &c[1], tpl_proxy(&c[2]), &c[3]))
                .into_owned();
        }
        tag
    });
    let re_segurl = Regex::new(r"<SegmentURL[^>]*/>").unwrap();
    let xml = re_segurl.replace_all(&xml, |caps: &regex::Captures| {
        let re_media = Regex::new(r#"(\bmedia=")([^"]+)(")"#).unwrap();
        re_media
            .replace_all(&caps[0], |c: &regex::Captures| {
                format!("{}{}{}", &c[1], tokenize_url(&resolve(manifest_url, &c[2]), headers, port), &c[3])
            })
            .into_owned()
    });
    let re_init = Regex::new(r#"(<SegmentBase[^>]*>\s*<Initialization[^>]*\bsourceURL=")([^"]+)(")"#).unwrap();
    let xml = re_init.replace_all(&xml, |c: &regex::Captures| {
        format!("{}{}{}", &c[1], tokenize_url(&resolve(manifest_url, &c[2]), headers, port), &c[3])
    });
    xml.into_owned()
}

pub fn rewrite_hls(text: &str, playlist_url: &str, headers: &HashMap<String, String>, port: u16) -> String {
    let is_master = text.contains("#EXT-X-STREAM-INF");
    let re_uri = Regex::new(r#"(URI=")([^"]+)(")"#).unwrap();
    let mut out = Vec::new();
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() {
            out.push(line.to_string());
            continue;
        }
        if s.starts_with('#') {
            let replaced = re_uri.replace_all(line, |c: &regex::Captures| {
                format!("{}{}{}", &c[1], tokenize_url(&resolve(playlist_url, &c[2]), headers, port), &c[3])
            });
            out.push(replaced.into_owned());
            continue;
        }
        let absu = resolve(playlist_url, s);
        if is_master {
            let base = dir_base(&absu);
            let suffix = match (url::Url::parse(&absu), url::Url::parse(&base)) {
                (Ok(u), Ok(b)) => {
                    let mut x = u.path()[b.path().len()..].to_string();
                    if let Some(q) = u.query() {
                        x.push('?');
                        x.push_str(q);
                    }
                    x
                }
                _ => absu.clone(),
            };
            let tid = new_token();
            registry().lock().unwrap().insert(
                tid.clone(),
                TokenEntry { base, headers: headers.clone(), manifest_url: None, playlist_url: None },
            );
            out.push(format!("http://127.0.0.1:{port}/hlsvar/{tid}/{}", suffix.trim_start_matches('/')));
        } else {
            out.push(tokenize_url(&absu, headers, port));
        }
    }
    out.join("\n") + "\n"
}

pub struct ProxyServer {
    pub port: u16,
}

static SERVER: OnceLock<ProxyServer> = OnceLock::new();

pub fn ensure_server() -> u16 {
    SERVER
        .get_or_init(|| {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind proxy lokal");
            let port = listener.local_addr().unwrap().port();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if let Ok(mut s) = stream {
                        std::thread::spawn(move || handle(&mut s, port));
                    }
                }
            });
            ProxyServer { port }
        })
        .port
}

/// Daftarkan PlayInfo ke proxy; kembalikan URL lokal siap putar + URL subtitle lokal.
pub fn register_play(info: &PlayInfo, subtitle: Option<&Subtitle>) -> (String, Option<String>) {
    let port = ensure_server();
    let tid = new_token();
    let base = dir_base(&info.url);
    let entry = TokenEntry {
        base,
        headers: info.headers.clone(),
        manifest_url: if info.kind == StreamKind::Dash { Some(info.url.clone()) } else { None },
        playlist_url: if info.kind == StreamKind::Hls { Some(info.url.clone()) } else { None },
    };
    registry().lock().unwrap().insert(tid.clone(), entry);
    let url = match info.kind {
        StreamKind::Dash => format!("http://127.0.0.1:{port}/manifest/{tid}.mpd"),
        StreamKind::Hls => format!("http://127.0.0.1:{port}/playlist/{tid}.m3u8"),
        StreamKind::Mp4 => tokenize_url(&info.url, &info.headers, port),
    };
    let sub_url = subtitle.map(|sub| {
        let sid = new_token();
        sub_registry().lock().unwrap().insert(sid.clone(), sub.url.clone());
        format!("http://127.0.0.1:{port}/subs/{sid}.vtt")
    });
    (url, sub_url)
}

fn respond(stream: &mut std::net::TcpStream, status: u16, ctype: &str, body: &[u8], extra: &[(&str, String)]) {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        404 => "Not Found",
        403 => "Forbidden",
        415 => "Unsupported Media Type",
        _ => "Bad Gateway",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn handle(stream: &mut std::net::TcpStream, port: u16) {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).unwrap_or(0);
    let req = String::from_utf8_lossy(&buf[..n]).into_owned();
    let mut lines = req.lines();
    let first = lines.next().unwrap_or("");
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut range: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                range = Some(v.trim().to_string());
            }
        }
    }
    let (path_only, query) = match path.split_once('?') {
        Some((p, q)) => (p.to_string(), Some(q.to_string())),
        None => (path.clone(), None),
    };
    let parts: Vec<&str> = path_only.trim_start_matches('/').splitn(3, '/').collect();

    match parts.first().copied() {
        Some("manifest") if parts.len() >= 2 => {
            let tid = parts[1].trim_end_matches(".mpd");
            let entry = registry().lock().unwrap().get(tid).cloned();
            match entry.and_then(|e| e.manifest_url.clone().map(|u| (e, u))) {
                Some((e, url)) => match http::fetch_bytes(&url, &e.headers, 40) {
                    Ok((raw, _, _)) => {
                        let xml = rewrite_dash(&String::from_utf8_lossy(&raw), &url, tid, &e.headers, port);
                        respond(stream, 200, "application/dash+xml", xml.as_bytes(), &[]);
                    }
                    Err(err) => respond(stream, 502, "text/plain", err.message.as_bytes(), &[]),
                },
                None => respond(stream, 404, "text/plain", b"token tidak ditemukan", &[]),
            }
        }
        Some("playlist") if parts.len() >= 2 => {
            let tid = parts[1].trim_end_matches(".m3u8");
            let entry = registry().lock().unwrap().get(tid).cloned();
            match entry.and_then(|e| e.playlist_url.clone().map(|u| (e, u))) {
                Some((e, url)) => serve_playlist(stream, &url, &e.headers, port),
                None => respond(stream, 404, "text/plain", b"token tidak ditemukan", &[]),
            }
        }
        Some("hlsvar") if parts.len() >= 3 => {
            let entry = registry().lock().unwrap().get(parts[1]).cloned();
            match entry {
                Some(e) => {
                    let mut url = format!("{}{}", e.base, parts[2]);
                    if let Some(q) = &query {
                        url.push('?');
                        url.push_str(q);
                    }
                    serve_playlist(stream, &url, &e.headers, port);
                }
                None => respond(stream, 404, "text/plain", b"token tidak ditemukan", &[]),
            }
        }
        Some("mseg") if parts.len() >= 3 => {
            let entry = registry().lock().unwrap().get(parts[1]).cloned();
            match entry {
                Some(e) => {
                    let mut url = format!("{}{}", e.base, parts[2]);
                    if let Some(q) = &query {
                        url.push('?');
                        url.push_str(q);
                    }
                    let mut headers = e.headers.clone();
                    headers.entry("User-Agent".into()).or_insert_with(|| http::UA.into());
                    if let Some(r) = &range {
                        headers.insert("Range".into(), r.clone());
                    }
                    match http::fetch_bytes(&url, &headers, 60) {
                        Ok((raw, ctype, status)) => {
                            respond(stream, if status == 0 { 200 } else { status }, &ctype, &raw, &[]);
                        }
                        Err(err) => respond(stream, 502, "text/plain", err.message.as_bytes(), &[]),
                    }
                }
                None => respond(stream, 404, "text/plain", b"token tidak ditemukan", &[]),
            }
        }
        Some("subs") if parts.len() >= 2 => {
            let sid = parts[1].trim_end_matches(".vtt");
            let url = sub_registry().lock().unwrap().get(sid).cloned();
            match url {
                Some(u) if crate::subtitle::host_allowed(&u) => {
                    let mut headers = HashMap::new();
                    headers.insert("User-Agent".into(), http::UA.into());
                    headers.insert(
                        "Referer".into(),
                        if u.contains("netpop") { "https://www.loklok.fun/".into() } else { "https://moviebox.ph/".into() },
                    );
                    match http::fetch_bytes(&u, &headers, 35) {
                        Ok((raw, _, _)) => match crate::subtitle::convert(&raw) {
                            Some(vtt) => respond(stream, 200, "text/vtt", &vtt, &[]),
                            None => respond(stream, 415, "text/plain", b"format subtitle tidak didukung", &[]),
                        },
                        Err(err) => respond(stream, 502, "text/plain", err.message.as_bytes(), &[]),
                    }
                }
                Some(_) => respond(stream, 403, "text/plain", b"host subtitle tidak diizinkan", &[]),
                None => respond(stream, 404, "text/plain", b"subtitle tidak ditemukan", &[]),
            }
        }
        _ => respond(stream, 404, "text/plain", b"tidak ditemukan", &[]),
    }
}

fn serve_playlist(stream: &mut std::net::TcpStream, url: &str, headers: &HashMap<String, String>, port: u16) {
    match http::fetch_bytes(url, headers, 40) {
        Ok((raw, _, _)) => {
            let text = rewrite_hls(&String::from_utf8_lossy(&raw), url, headers, port);
            respond(stream, 200, "application/vnd.apple.mpegurl", text.as_bytes(), &[]);
        }
        Err(err) => respond(stream, 502, "text/plain", err.message.as_bytes(), &[]),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rewrite_hls_segments() {
        let out = super::rewrite_hls(
            "#EXTM3U\n#EXTINF:6,\nseg1.ts?auth_key=abc\n",
            "https://cdn.example.com/a/b/list.m3u8",
            &Default::default(),
            9999,
        );
        assert!(out.contains("http://127.0.0.1:9999/mseg/"));
        assert!(out.contains("seg1.ts?auth_key=abc"));
    }
    #[test]
    fn rewrite_dash_template() {
        let out = super::rewrite_dash(
            "<MPD><BaseURL>https://x/</BaseURL><SegmentTemplate media=\"v/$Number$.m4s\" initialization=\"v/init.mp4\"/></MPD>",
            "https://cdn.example.com/a/manifest.mpd",
            "tok123",
            &Default::default(),
            9999,
        );
        assert!(out.contains("http://127.0.0.1:9999/mseg/tok123/v/$Number$.m4s"));
        assert!(!out.contains("BaseURL"));
    }
}
