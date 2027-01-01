//! Jalur caption MovieBox via API mobile — port moviebox_mobile.py.
use crate::http;
use crate::model::Subtitle;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use hmac::{Hmac, Mac};
use md5::{Digest, Md5};
use serde_json::{json, Value};
use std::sync::Mutex;

const HOSTS: [&str; 6] = [
    "https://api6.aoneroom.com",
    "https://api5.aoneroom.com",
    "https://api4.aoneroom.com",
    "https://api4sg.aoneroom.com",
    "https://api6sg.aoneroom.com",
    "https://api.inmoviebox.com",
];
const SIGN_SECRET: [u8; 30] = [
    0xEF, 0xA8, 0x91, 0x97, 0x4E, 0xEC, 0xD3, 0x14, 0x8D, 0xF6, 0x3A, 0xA6, 0x11, 0x60, 0x2D, 0xEF,
    0xD1, 0x01, 0x25, 0x9B, 0xA5, 0x21, 0x02, 0x2C, 0x57, 0xAE, 0x05, 0x66, 0xBD, 0x8E,
];
const CERT_SHA256: &str = "03d4b741632d136bc23e2de4c6adcdb7712f1980b619c183221801730bbd0410";

struct State {
    token: String,
    token_at: i64,
    active_host: i32,
}
static STATE: Mutex<State> = Mutex::new(State { token: String::new(), token_at: 0, active_host: -1 });

fn md5_hex(data: &[u8]) -> String {
    format!("{:x}", Md5::digest(data))
}
fn client_token(ts: i64) -> String {
    let rev: String = ts.to_string().chars().rev().collect();
    format!("{ts},{}", md5_hex(rev.as_bytes()))
}
fn build_tag(ts: i64) -> String {
    let stamp = format!("{}{:03}000{}", ts / 1000, ts % 1000, ts % 1000);
    format!("{stamp}.{}", md5_hex(format!("{CERT_SHA256}oneroom{stamp}").as_bytes()))
}
fn sorted_query(path: &str) -> String {
    let Some(q) = path.split('?').nth(1) else { return String::new() };
    let mut pairs: Vec<(&str, &str)> = q
        .split('&')
        .filter_map(|p| p.split_once('=').or(Some((p, ""))))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    pairs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&")
}
fn tr_signature(method: &str, path: &str, body: Option<&str>, ts: i64) -> String {
    let canon_path = path.split('?').next().unwrap_or(path);
    let sq = sorted_query(path);
    let canon_url = if sq.is_empty() { canon_path.to_string() } else { format!("{canon_path}?{sq}") };
    let (body_hash, body_len) = match body {
        Some(b) => (md5_hex(&b.as_bytes()[..b.len().min(102400)]), b.len().to_string()),
        None => (String::new(), String::new()),
    };
    let canonical = [method, "application/json", "application/json", &body_len, &ts.to_string(), &body_hash, &canon_url].join("\n");
    let mut mac = <Hmac<Md5> as Mac>::new_from_slice(&SIGN_SECRET).expect("hmac");
    mac.update(canonical.as_bytes());
    format!("{ts}|2|{}", B64.encode(mac.finalize().into_bytes()))
}

fn raw_call(base: &str, path: &str, payload: Option<Value>, token: &str) -> (u16, Option<Value>, Option<String>) {
    let body = payload.map(|p| serde_json::to_string(&p).unwrap_or_default());
    let method = if body.is_some() { "POST" } else { "GET" };
    let ts = http::now_ms();
    let tag = build_tag(ts);
    let info = json!({
        "package_name": "com.community.oneroom",
        "version_name": "4.0.01.0813.03",
        "version_code": 50020119,
        "os": "android",
        "os_version": "12",
        "install_ch": "ps",
        "device_id": "a1b2c3d4e5f60718293a4b5c6d7e8f90",
        "install_store": "ps",
        "gaid": "123e4567-e89b-12d3-a456-426614174000",
        "brand": "Redmi",
        "model": "2201117TG",
        "system_language": "en",
        "net": "NETWORK_WIFI",
        "region": "US",
        "timezone": "Asia/Jakarta",
        "sp_code": "40401",
        "X-Play-Mode": "2",
        "X-Client-Build": tag,
    });
    let mut headers = vec![
        ("User-Agent".into(), "com.community.oneroom/50020119 (Linux; U; Android 12; en_US; 2201117TG; Build/S1B.220414.015; Cronet/135.0.7012.3)".into()),
        ("Accept".into(), "application/json".into()),
        ("Content-Type".into(), "application/json".into()),
        ("x-client-token".into(), client_token(ts)),
        ("x-tr-signature".into(), tr_signature(method, path, body.as_deref(), ts)),
        ("x-client-build".into(), tag),
        ("x-client-info".into(), serde_json::to_string(&info).unwrap_or_default()),
        ("x-client-status".into(), "0".into()),
    ];
    if !token.is_empty() {
        headers.push(("Authorization".into(), format!("Bearer {token}")));
    }
    let agent = http::agent(25);
    match http::request(&agent, method, &format!("{base}{path}"), &headers, body.map(|b| b.into_bytes())) {
        Ok(resp) => {
            let xu_token = resp
                .headers
                .get("x-user")
                .and_then(|xu| serde_json::from_str::<Value>(xu).ok())
                .and_then(|v| v.get("token").and_then(|t| t.as_str()).map(|x| x.to_string()));
            let parsed = serde_json::from_slice::<Value>(&resp.body).ok();
            (resp.status, parsed, xu_token)
        }
        Err(_) => (0, None, None),
    }
}

fn login(state: &mut State) -> bool {
    if !state.token.is_empty() && http::now_ms() - state.token_at < 6 * 3600 * 1000 {
        return true;
    }
    for i in 0..HOSTS.len() {
        let idx = (i + (state.active_host.max(0) as usize) + 1) % HOSTS.len();
        let (status, body, _) = raw_call(HOSTS[idx], "/wefeed-mobile-bff/user-api/visitor-login", Some(json!({})), &state.token.clone());
        if status == 200 {
            if let Some(tok) = body.as_ref().and_then(|b| b["data"]["token"].as_str()) {
                state.token = tok.to_string();
                state.token_at = http::now_ms();
                state.active_host = idx as i32;
                return true;
            }
        }
    }
    false
}

fn call_api(path: &str) -> Option<Value> {
    let mut state = STATE.lock().unwrap();
    if !login(&mut state) {
        return None;
    }
    for i in 0..HOSTS.len() {
        let idx = ((state.active_host.max(0) as usize) + i) % HOSTS.len();
        let token = state.token.clone();
        let (status, body, xu) = raw_call(HOSTS[idx], path, None, &token);
        if let Some(t) = xu {
            state.token = t;
            state.token_at = http::now_ms();
        }
        if status == 200 {
            if let Some(b) = body {
                let code = b.get("code").and_then(|c| c.as_i64());
                if code == Some(0) || b.get("data").is_some() {
                    state.active_host = idx as i32;
                    return b.get("data").cloned();
                }
                if code == Some(441) || code == Some(401) {
                    state.token.clear();
                    if login(&mut state) {
                        let token = state.token.clone();
                        let (s2, b2, _) = raw_call(HOSTS[idx], path, None, &token);
                        if s2 == 200 {
                            return b2.and_then(|b| b.get("data").cloned());
                        }
                    }
                    continue;
                }
                return b.get("data").cloned();
            }
        }
    }
    None
}

fn is_notice_url(u: &str) -> bool {
    let l = u.to_lowercase();
    l.contains("macdn.aoneroom.com") && l.contains("/other/")
}

pub fn captions(subject_id: &str, is_tv: bool, season: i64, episode: i64) -> Vec<Subtitle> {
    let mut good: Vec<String> = Vec::new();
    let mut decoy: Vec<String> = Vec::new();
    for res in [360, 480, 1080] {
        let path = if is_tv {
            format!(
                "/wefeed-mobile-bff/subject-api/resource/v2?subjectId={subject_id}&page=1&perPage=20&all=0&startPosition={episode}&endPosition={episode}&pagerMode=2&resolution={res}&se={season}&epFrom={episode}&epTo={episode}&isVip=true"
            )
        } else {
            format!("/wefeed-mobile-bff/subject-api/resource?subjectId={subject_id}&page=1&perPage=20&resolution={res}")
        };
        if let Some(data) = call_api(&path) {
            if let Some(list) = data.get("list").and_then(|v| v.as_array()) {
                for x in list {
                    let rid = crate::model::s(&x["resourceId"]);
                    if rid.is_empty() {
                        continue;
                    }
                    let link = crate::model::s(&x["resourceLink"]);
                    if is_notice_url(&link) {
                        decoy.push(rid);
                    } else {
                        good.push(rid);
                    }
                }
            }
        }
    }
    let mut path = format!("/wefeed-mobile-bff/subject-api/play-info/v2?subjectId={subject_id}");
    if is_tv {
        path.push_str(&format!("&se={season}&ep={episode}"));
    }
    if let Some(data) = call_api(&path) {
        if let Some(streams) = data.get("streams").and_then(|v| v.as_array()) {
            for s in streams {
                let id = crate::model::s(&s["id"]);
                if !id.is_empty() && !is_notice_url(&crate::model::s(&s["url"])) {
                    good.push(id);
                }
            }
        }
    }
    good.extend(decoy);
    good.dedup();
    for vid in good.iter().take(8) {
        let path = format!("/wefeed-mobile-bff/subject-api/get-ext-captions?subjectId={subject_id}&resourceId={vid}");
        if let Some(data) = call_api(&path) {
            let mut out = Vec::new();
            if let Some(caps) = data.get("extCaptions").and_then(|v| v.as_array()) {
                for c in caps {
                    let url = crate::model::s(&c["url"]);
                    if !url.is_empty() {
                        out.push(Subtitle {
                            label: {
                                let l = crate::loklok::first_str(c, &["lanName", "lan"]);
                                if l.is_empty() { "Subtitle".into() } else { l }
                            },
                            lang: crate::model::s(&c["lan"]),
                            url,
                        });
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }
    Vec::new()
}
