use crate::model::{ApiError, ApiResult};
use std::collections::HashMap;
use std::time::Duration;

pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

pub fn agent(timeout_secs: u64) -> ureq::Agent {
    let mut builder = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .http_status_as_error(false)
        .max_idle_connections(24)
        .max_idle_connections_per_host(12)
        .user_agent(UA);
    // hormati proxy lingkungan (HTTPS_PROXY/HTTP_PROXY) bila ada
    if let Ok(uri) = std::env::var("HTTPS_PROXY").or_else(|_| std::env::var("https_proxy")) {
        if let Ok(proxy) = ureq::Proxy::new(&uri) {
            builder = builder.proxy(Some(proxy));
        }
    }
    builder.build().into()
}

pub struct Resp {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}
impl Resp {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> ApiResult<serde_json::Value> {
        serde_json::from_slice(&self.body)
            .map_err(|e| ApiError::new(format!("Respons bukan JSON valid: {e}")))
    }
}

pub fn request(
    agent: &ureq::Agent,
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<Vec<u8>>,
) -> ApiResult<Resp> {
    let mut resp = if method == "POST" {
        let mut req = agent.post(url);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        match body {
            Some(b) => req.send(b.as_slice()),
            None => req.send_empty(),
        }
    } else {
        let mut req = agent.get(url);
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        req.call()
    }
    .map_err(|e| ApiError::new(format!("Gagal menghubungi server: {e}")))?;
    let status = resp.status().as_u16();
    let mut hdrs = HashMap::new();
    for (k, v) in resp.headers() {
        if let Ok(vs) = v.to_str() {
            hdrs.insert(k.as_str().to_lowercase(), vs.to_string());
        }
    }
    let body = resp
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| ApiError::new(format!("Gagal membaca respons: {e}")))?;
    Ok(Resp { status, headers: hdrs, body })
}

pub fn get_json(url: &str) -> ApiResult<serde_json::Value> {
    let a = agent(40);
    let r = request(&a, "GET", url, &[], None)?;
    if r.status == 429 {
        return Err(ApiError::coded("Terlalu banyak request (rate limit), coba lagi sebentar.", "429", 429));
    }
    if r.status >= 400 {
        return Err(ApiError::new(format!("Server membalas HTTP {}", r.status)));
    }
    r.json()
}

pub fn fetch_bytes(url: &str, headers: &HashMap<String, String>, timeout_secs: u64) -> ApiResult<(Vec<u8>, String, u16)> {
    let a = agent(timeout_secs);
    let hdrs: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let r = request(&a, "GET", url, &hdrs, None)?;
    let ctype = r.headers.get("content-type").cloned().unwrap_or_else(|| "application/octet-stream".into());
    Ok((r.body, ctype, r.status))
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn query_string(pairs: &[(&str, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", urlencoding(k), urlencoding(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// encodeURIComponent gaya JS (untuk signing LokLok _w_t)
pub fn js_encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Agent bersama untuk unduhan poster: koneksi CDN dipakai ulang (keep-alive).
pub fn fetch_bytes_shared(url: &str, headers: &HashMap<String, String>) -> ApiResult<(Vec<u8>, String, u16)> {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let a = AGENT.get_or_init(|| agent(20));
    let hdrs: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let r = request(a, "GET", url, &hdrs, None)?;
    let ctype = r.headers.get("content-type").cloned().unwrap_or_else(|| "application/octet-stream".into());
    Ok((r.body, ctype, r.status))
}
