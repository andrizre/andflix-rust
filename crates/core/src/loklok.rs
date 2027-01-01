//! Client LokLok bertanda tangan — port persis loklok_client.py (Andflix).
use crate::http;
use crate::model::*;
use aes::Aes128;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ecb::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyInit};
use hmac::{Hmac, Mac};
use md5::{Digest, Md5};
use rsa::{pkcs8::DecodePublicKey, Pkcs1v15Encrypt, RsaPublicKey};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const API_BASE: &str = "https://api.loklok.fun";
const PUB_B64: &str = "MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQCR0hi0Ah2EkHEL0bMsyQUPn8A10ZW42z9LtfSiUSMaf3lw/sfqRcMTmh4m8+sBnK2a5PWKLTG2CW/HWYydN5n1BU63c9yYMAoUD+52usxxsMaELLOb+xEv6LRW5oquDck7ZWj0xkSfHc4UXUa1l1FwVXQS+qFIRDJGXgPCUEGVmwIDAQAB";

fn aes_enc_b64(text: &str, key_text: &str) -> String {
    let key = key_text.as_bytes();
    let enc = ecb::Encryptor::<Aes128>::new_from_slice(key).expect("kunci 16 byte");
    let buf = enc.encrypt_padded_vec_mut::<Pkcs7>(text.as_bytes());
    B64.encode(buf)
}
fn aes_dec_b64(b64text: &str, key_text: &str) -> Option<String> {
    let raw = B64.decode(b64text).ok()?;
    let dec = ecb::Decryptor::<Aes128>::new_from_slice(key_text.as_bytes()).ok()?;
    let out = dec.decrypt_padded_vec_mut::<Pkcs7>(&raw).ok()?;
    String::from_utf8(out).ok()
}

fn hf(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => "null".into(),
        _ => serde_json::to_string(v).unwrap_or_default(),
    }
}
fn oc(e: &serde_json::Map<String, Value>) -> String {
    let sorted: BTreeMap<&String, &Value> = e.iter().collect();
    let mut out = String::new();
    for (_k, n) in sorted {
        match n {
            Value::String(x) => {
                if !x.is_empty() {
                    out.push_str(&http::js_encode_uri_component(x));
                }
            }
            Value::Array(a) => {
                for r in a {
                    match r {
                        Value::String(x) => out.push_str(x),
                        Value::Object(o) => out.push_str(&oc(o)),
                        _ => out.push_str(&hf(r)),
                    }
                }
            }
            _ => out.push_str(&hf(n)),
        }
    }
    out
}
fn im(e: Option<&Value>) -> String {
    match e {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(x)) => match serde_json::from_str::<Value>(x) {
            Ok(v) => im(Some(&v)),
            Err(_) => String::new(),
        },
        Some(Value::Object(o)) => oc(o),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_object().map(|o| oc(o)))
            .collect(),
        _ => String::new(),
    }
}
fn et(query: &[(String, String)]) -> String {
    let sorted: BTreeMap<&String, &String> = query.iter().map(|(k, v)| (k, v)).collect();
    sorted.values().filter(|v| !v.is_empty()).map(|v| v.as_str()).collect()
}


/// Pesan Bahasa Indonesia untuk kode error LokLok yang dikenal.
/// Kode upstream selalu disertakan agar tidak ada info yang disembunyikan.
pub fn loklok_error_message(code: &str, upstream_msg: &str) -> String {
    let base = if code == "A0400" {
        "Email atau password LokLok salah, atau formatnya tidak diterima server. Periksa lagi lalu coba masuk."
    } else if code == "A0230" {
        "Sesi LokLok tidak valid atau belum login. Login di Pengaturan → Akun LokLok."
    } else if code.starts_with("FDLS") {
        "Server LokLok sedang membatasi request (transcoding). Tunggu sebentar lalu coba lagi."
    } else if code == "A0001" {
        "Akun LokLok tidak ditemukan atau kredensial ditolak server."
    } else {
        return if upstream_msg.is_empty() {
            format!("Error LokLok (kode {code}).")
        } else {
            format!("{upstream_msg} (kode {code})")
        };
    };
    format!("{base} (kode {code})")
}

pub struct LokLokClient {
    pub device_id: String,
    token: Mutex<Option<String>>,
    last_call: Mutex<Option<Instant>>,
    agent: ureq::Agent,
    pub_key: RsaPublicKey,
}

impl LokLokClient {
    pub fn new(device_id: String, token: Option<String>) -> Self {
        let pem = format!(
            "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----",
            PUB_B64.as_bytes().chunks(64).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\n")
        );
        let pub_key = RsaPublicKey::from_public_key_pem(&pem).expect("public key LokLok valid");
        Self {
            device_id,
            token: Mutex::new(token),
            last_call: Mutex::new(None),
            agent: http::agent(35),
            pub_key,
        }
    }
    pub fn set_token(&self, t: Option<String>) {
        *self.token.lock().unwrap() = t;
    }
    pub fn token(&self) -> Option<String> {
        self.token.lock().unwrap().clone()
    }
    pub fn logged_in(&self) -> bool {
        self.token().is_some()
    }

    fn headers(&self, query: &[(String, String)], body: Option<&Value>, token: Option<&str>) -> (Vec<(String, String)>, String) {
        use rand::RngCore;
        let mut rnd = [0u8; 8];
        rand::thread_rng().fill_bytes(&mut rnd);
        let aeskey: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
        let now = http::now_ms().to_string();
        let s = if !query.is_empty() { et(query) } else { im(body) };
        let sign = format!("{:x}", Md5::digest(aes_enc_b64(&format!("{s}{now}"), &aeskey).as_bytes()));
        let mut rng = rand::thread_rng();
        let aes_key_b64 = B64.encode(
            self.pub_key
                .encrypt(&mut rng, Pkcs1v15Encrypt, aeskey.as_bytes())
                .expect("RSA encrypt"),
        );
        let usertype_src = aes_enc_b64(&self.device_id, &PUB_B64[..16]);
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(aeskey.as_bytes()).expect("hmac key");
        mac.update(usertype_src.as_bytes());
        let usertype = mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut h = vec![
            ("Content-Type".into(), "application/json".into()),
            ("aesKey".into(), aes_key_b64),
            ("aesKey_Internal".into(), aeskey.clone()),
            ("clientType".into(), "web-loklok".into()),
            ("currentTime".into(), now),
            ("deviceId".into(), self.device_id.clone()),
            ("keke".into(), "false".into()),
            ("lang".into(), "en".into()),
            ("sign".into(), sign),
            ("timezone".into(), "GMT+07:00".into()),
            ("usertype".into(), usertype),
            ("versionCode".into(), "32".into()),
            ("User-Agent".into(), http::UA.into()),
            ("Origin".into(), "https://www.loklok.fun".into()),
            ("Referer".into(), "https://www.loklok.fun/".into()),
        ];
        if let Some(t) = token {
            h.push(("token".into(), t.to_string()));
        }
        (h, aeskey)
    }

    fn raw_call(&self, method: &str, path: &str, query: &[(String, String)], body: Option<&Value>, token: Option<&str>) -> ApiResult<Value> {
        self.raw_call_agent(&self.agent, method, path, query, body, token)
    }

    fn raw_call_agent(&self, agent: &ureq::Agent, method: &str, path: &str, query: &[(String, String)], body: Option<&Value>, token: Option<&str>) -> ApiResult<Value> {
        let (headers, aeskey) = self.headers(query, body, token);
        let mut url = format!("{API_BASE}{path}");
        if !query.is_empty() {
            let pairs: Vec<(&str, String)> = query.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            url.push('?');
            url.push_str(&http::query_string(&pairs));
        }
        let body_bytes = if method == "POST" {
            Some(body.map(|b| serde_json::to_vec(b).unwrap_or_default()).unwrap_or_default())
        } else {
            None
        };
        let resp = http::request(agent, method, &url, &headers, body_bytes)?;
        let mut payload: Value = serde_json::from_slice(&resp.body)
            .map_err(|_| ApiError::new(format!("Respons LokLok bukan JSON (HTTP {})", resp.status)))?;
        if resp.headers.get("ecy").map(|v| v.as_str()) == Some("1") {
            if let Some(data_str) = payload.get("data").and_then(|d| d.as_str()).map(|x| x.to_string()) {
                if let Some(dec) = aes_dec_b64(&data_str, &aeskey) {
                    if let Ok(dec_v) = serde_json::from_str::<Value>(&dec) {
                        if dec_v.get("data").is_some() && dec_v.get("code").is_some() {
                            payload = dec_v;
                        } else if let Some(obj) = payload.as_object_mut() {
                            obj.insert("data".into(), dec_v);
                        }
                    }
                }
            }
        }
        Ok(payload)
    }

    /// Login email+password; password hanya dipakai sesaat, tidak disimpan.
    pub fn login(&self, email: &str, password: &str) -> ApiResult<Value> {
        // timeout tegas 20 dtk: login tidak boleh menggantung tanpa status akhir
        let agent = http::agent(20);
        let p = self.raw_call_agent(
            &agent,
            "POST",
            "/user/auth/pc/login",
            &[],
            Some(&json!({"param": email, "pwd": password, "loginType": "email"})),
            None,
        )?;
        let d = p.get("data").cloned().unwrap_or(Value::Null);
        if let Some(tok) = d.get("token").and_then(|t| t.as_str()) {
            self.set_token(Some(tok.to_string()));
            return Ok(d);
        }
        let code = p.get("code").map(|c| s(c)).unwrap_or_default();
        let upstream = p.get("msg").and_then(|m| m.as_str()).unwrap_or("");
        Err(ApiError::coded(
            if code.is_empty() {
                if upstream.is_empty() { "Login LokLok gagal.".to_string() } else { upstream.to_string() }
            } else {
                loklok_error_message(&code, upstream)
            },
            code,
            401,
        ))
    }

    pub fn user_info(&self) -> Option<Value> {
        let tok = self.token()?;
        let p = self.raw_call("POST", "/auth/pc/userInfo", &[], None, Some(&tok)).ok()?;
        p.get("data").cloned()
    }

    pub fn call(&self, method: &str, path: &str, query: Vec<(String, String)>, body: Option<Value>) -> ApiResult<Value> {
        // serialisasi + jeda minimum 0.35 dtk (seperti loklok_client.py)
        {
            let mut last = self.last_call.lock().unwrap();
            if let Some(t) = *last {
                let gap = t.elapsed();
                if gap < Duration::from_millis(350) {
                    std::thread::sleep(Duration::from_millis(350) - gap);
                }
            }
            *last = Some(Instant::now());
        }
        let delays = [0.6, 1.5, 3.0, 5.0, 8.0];
        let mut last_err: Option<ApiError> = None;
        for attempt in 0..=delays.len() {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs_f64(delays[attempt - 1]));
                *self.last_call.lock().unwrap() = Some(Instant::now());
            }
            let token = self.token();
            let p = match self.raw_call(method, path, &query, body.as_ref(), token.as_deref()) {
                Ok(p) => p,
                Err(e) => {
                    last_err = Some(e);
                    continue;
                }
            };
            let data = p.get("data").cloned().unwrap_or(Value::Null);
            let inner = data.get("code").map(|c| s(c));
            let outer = p.get("code").map(|c| s(c));
            let is_fdls = |c: &Option<String>| c.as_deref().map(|x| x.starts_with("FDLS")).unwrap_or(false);
            if is_fdls(&inner) || is_fdls(&outer) {
                let code = inner.or(outer).unwrap_or_default();
                last_err = Some(ApiError::coded(loklok_error_message(&code, ""), code, 429));
                continue;
            }
            if outer.as_deref() == Some("A0230") || inner.as_deref() == Some("A0230") {
                return Err(ApiError::coded(loklok_error_message("A0230", ""), "A0230", 401));
            }
            if let Some(code) = &outer {
                if code != "00000" && !code.is_empty() {
                    return Err(ApiError::coded(
                        loklok_error_message(&code, p.get("msg").and_then(|m| m.as_str()).unwrap_or("")),
                        code.clone(),
                        502,
                    ));
                }
            }
            return Ok(data);
        }
        Err(last_err.unwrap_or_else(|| ApiError::new("Request LokLok gagal")))
    }

    fn q(pairs: &[(&str, String)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    pub fn navigation(&self) -> ApiResult<Value> {
        self.call("GET", "/home/pc/navigationBar", vec![], None)
    }
    pub fn home(&self, navigation_id: &str, page: i64) -> ApiResult<Value> {
        self.call("GET", "/home/pc/getHome", Self::q(&[("navigationId", navigation_id.into()), ("page", page.to_string())]), None)
    }
    pub fn rank(&self, navigation_id: &str, size: i64, page: i64) -> ApiResult<Value> {
        self.call(
            "GET",
            "/home/pc/getHomeRank",
            Self::q(&[("navigationId", navigation_id.into()), ("size", size.to_string()), ("page", page.to_string())]),
            None,
        )
    }
    pub fn detail_raw(&self, id: &str, category: i64) -> ApiResult<Value> {
        self.call(
            "GET",
            "/cms/pc/movieDrama/get",
            Self::q(&[("id", id.into()), ("category", category.to_string()), ("reliableDef", "0".into())]),
            None,
        )
    }
    pub fn episodes_raw(&self, id: &str, category: i64) -> ApiResult<Value> {
        self.call(
            "GET",
            "/cms/pc/movieDrama/queryEpisodeList",
            Self::q(&[("id", id.into()), ("category", category.to_string())]),
            None,
        )
    }
    pub fn like(&self, id: &str, category: i64, size: i64) -> ApiResult<Value> {
        self.call("POST", "/cms/pc/movieDrama/likeList", vec![], Some(json!({"contentId": id, "category": category, "size": size})))
    }
    pub fn search_raw(&self, keyword: &str, from: i64, size: i64, sort: &str) -> ApiResult<Value> {
        self.call(
            "POST",
            "/cms/pc/search/searchWithKeyWord",
            vec![],
            Some(json!({"from": from, "size": size, "searchKeyWord": keyword, "sort": sort})),
        )
    }
    pub fn screen(&self, body: Value) -> ApiResult<Value> {
        self.call("POST", "/cms/pc/search/screen/list", vec![], Some(body))
    }
    pub fn play_info_raw(&self, id: &str, category: i64, episode_id: &str, definition: &str) -> ApiResult<Value> {
        self.call(
            "GET",
            "/media/pc/getPlayInfo",
            Self::q(&[
                ("contentId", id.into()),
                ("category", category.to_string()),
                ("episodeId", episode_id.into()),
                ("definition", definition.into()),
            ]),
            None,
        )
    }

    // ---------- normalisasi + katalog tingkat tinggi ----------
    pub fn catalog(&self) -> ApiResult<Catalog> {
        let mut tabs = Vec::new();
        let mut home_id = "1000004".to_string();
        if let Ok(nav) = self.navigation() {
            if let Some(list) = nav.get("navigationBarItemList").and_then(|v| v.as_array()) {
                for n in list {
                    let tab = NavTab {
                        id: s(&n["id"]),
                        name: s(&n["name"]),
                        kind: s(&n["redirectContentType"]),
                    };
                    if tab.kind == "HOME" {
                        home_id = tab.id.clone();
                    }
                    if !tab.id.is_empty() {
                        tabs.push(tab);
                    }
                }
            }
        }
        // rantai fallback: home -> rank -> screen/list
        if let Ok(data) = self.home(&home_id, 0) {
            let cat = parse_home_sections(&data, tabs.clone());
            if !cat.hero.is_empty() || cat.sections.iter().any(|x| !x.items.is_empty()) {
                return Ok(cat);
            }
        }
        let mut sections: Vec<Section> = Vec::new();
        if let Ok(rank) = self.rank("1000079", 24, 0) {
            let items = extract_items(&rank);
            if !items.is_empty() {
                sections.push(Section { title: "Peringkat Teratas".into(), items });
            }
        }
        let screen_body = json!({
            "size": 28,
            "params": "MOVIE,TV,VARIETY,COMIC,DOCUMENTARY,TVSPECIAL,MINISERIES,SETI,TALK",
            "searchScreeningName": "ALL",
            "from": "0",
            "sort": ""
        });
        let screen = self.screen(screen_body)?;
        let items = extract_items(&screen);
        if items.is_empty() && sections.is_empty() {
            return Err(ApiError::new("Katalog LokLok kosong dari server (home/rank/screen semua kosong)."));
        }
        let hero: Vec<Item> = items.iter().take(8).cloned().collect();
        if !items.is_empty() {
            sections.push(Section { title: "Jelajahi LokLok".into(), items });
        }
        Ok(Catalog { hero, sections, tabs })
    }

    pub fn popular(&self) -> ApiResult<Vec<Item>> {
        if let Ok(rank) = self.rank("1000079", 24, 0) {
            let items = extract_items(&rank);
            if !items.is_empty() {
                return Ok(items);
            }
        }
        let screen = self.screen(json!({
            "size": 28,
            "params": "MOVIE,TV,VARIETY,COMIC,DOCUMENTARY,TVSPECIAL,MINISERIES,SETI,TALK",
            "searchScreeningName": "ALL", "from": "0", "sort": ""
        }))?;
        Ok(extract_items(&screen))
    }

    pub fn search(&self, keyword: &str) -> ApiResult<Vec<Item>> {
        let data = self.search_raw(keyword, 0, 28, "")?;
        Ok(extract_items(&data))
    }

    pub fn detail(&self, id: &str, category: i64) -> ApiResult<Detail> {
        let data = self.detail_raw(id, category)?;
        let mut item = norm_lok(&data).unwrap_or_default();
        item.provider = Provider::LokLok;
        if item.id.is_empty() {
            item.id = id.to_string();
        }
        item.category = category;
        let mut episodes = parse_episodes(data.get("episodeVo").cloned().unwrap_or(Value::Null));
        if let Ok(list) = self.episodes_raw(id, category) {
            let list_eps = parse_episodes(list);
            episodes = merge_episodes(episodes, list_eps);
        }
        if episodes.is_empty() {
            if let Some(ep) = data.get("episodeVo") {
                if ep.is_object() {
                    episodes = parse_episodes(Value::Array(vec![ep.clone()]));
                }
            }
        }
        let cast = data
            .get("starList")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .map(|c| CastMember {
                        name: first_str(c, &["localName", "name", "starName", "actorName", "englishName", "originalName"]),
                        role: first_str(c, &["roleName", "role", "characterName", "playRole"]),
                        image: first_str(c, &["image", "avatar", "photo", "headImg", "upImgUrl", "cover"]),
                    })
                    .filter(|c| !c.name.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let mut recommendations: Vec<Item> = Vec::new();
        let mut push_recs = |items: Vec<Item>, recs: &mut Vec<Item>| {
            for it in items {
                if it.id != id && !recs.iter().any(|r: &Item| r.id == it.id) {
                    recs.push(it);
                }
            }
        };
        if let Some(embedded) = data.get("likeList") {
            push_recs(extract_items(embedded), &mut recommendations);
        }
        if let Some(refs) = data.get("refList") {
            push_recs(extract_items(refs), &mut recommendations);
        }
        if let Ok(like) = self.like(id, category, 20) {
            push_recs(extract_items(&like), &mut recommendations);
        }
        recommendations.truncate(20);
        let mut facts = vec![
            ("Sumber".into(), "LokLok".into()),
            ("Tipe".into(), if category == 1 { "Serial".into() } else { "Film".into() }),
        ];
        if !item.year.is_empty() {
            facts.push(("Tahun".into(), item.year.clone()));
        }
        if item.rating > 0.0 {
            facts.push(("Skor".into(), format!("{:.1} / 10", item.rating)));
        }
        if !item.genres.is_empty() {
            facts.push(("Genre".into(), item.genres.join(", ")));
        }
        if !item.country.is_empty() {
            facts.push(("Negara".into(), item.country.clone()));
        }
        if !episodes.is_empty() {
            facts.push(("Episode".into(), episodes.len().to_string()));
        }
        Ok(Detail { item, episodes, cast, recommendations, facts })
    }

    pub fn play(&self, id: &str, category: i64, episode_id: &str, definition: &str) -> ApiResult<PlayInfo> {
        if !self.logged_in() {
            return Err(ApiError::coded(
                "Playback LokLok wajib login. Login di Pengaturan → Akun LokLok. (kode A0230)",
                "A0230",
                401,
            ));
        }
        let data = self.play_info_raw(id, category, episode_id, definition)?;
        let url = first_str(&data, &["mediaUrl", "url", "playUrl"]);
        if url.is_empty() {
            return Err(ApiError::new("URL stream LokLok tidak tersedia dari sumber."));
        }
        let subtitles = parse_subtitles(data.get("subtitlingList").cloned().unwrap_or(Value::Null));
        Ok(PlayInfo {
            url,
            kind: StreamKind::Hls,
            headers: Default::default(),
            duration_secs: i64_of(&data["totalDuration"]),
            codec: String::new(),
            resolutions: vec![],
            subtitles,
            preview_secs: i64_of(&data["freeDuration"]),
            quality_label: first_str(&data, &["currentDefinition", "definition"]),
        })
    }
}

pub fn first_str(v: &Value, keys: &[&str]) -> String {
    for k in keys {
        let x = s(&v[*k]);
        if !x.is_empty() {
            return x;
        }
    }
    String::new()
}

pub fn lok_id_of(it: &Value) -> String {
    let jump = s(&it["jumpAddress"]);
    if let Some(pos) = jump.find("id=") {
        let rest = &jump[pos + 3..];
        let id: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !id.is_empty() {
            return id;
        }
    }
    first_str(it, &["cid", "contentId", "id"])
}
pub fn lok_category_of(it: &Value) -> i64 {
    let jump = s(&it["jumpAddress"]);
    if let Some(pos) = jump.find("type=") {
        let rest = &jump[pos + 5..];
        if let Some(d) = rest.chars().next().and_then(|c| c.to_digit(10)) {
            return d as i64;
        }
    }
    if !s(&it["category"]).is_empty() {
        return i64_of(&it["category"]);
    }
    if !s(&it["domainType"]).is_empty() {
        return i64_of(&it["domainType"]);
    }
    let ct = first_str(it, &["contentType", "subType"]).to_uppercase();
    if ["DRAMA", "TV", "COMIC"].contains(&ct.as_str()) {
        return 1;
    }
    if ct == "MOVIE" {
        return 0;
    }
    if it.get("drameTypeVo").is_some() {
        return 1;
    }
    0
}

pub fn norm_lok(it: &Value) -> Option<Item> {
    let id = lok_id_of(it);
    if id.is_empty() {
        return None;
    }
    let category = lok_category_of(it);
    let mut genres = str_list(&it["tagNameList"]);
    if genres.is_empty() {
        genres = str_list(&it["tagList"]);
    }
    let year_raw = first_str(it, &["year", "releaseTime"]);
    Some(Item {
        provider: Provider::LokLok,
        id,
        category,
        title: {
            let t = first_str(it, &["title", "name", "videoName", "contentTitle"]);
            if t.is_empty() { "Tanpa Judul".into() } else { t }
        },
        poster: first_str(it, &["coverVerticalUrl", "verticalImage", "verticalUrl", "imageUrl", "cover", "coverHorizontalUrl"]),
        backdrop: first_str(it, &["coverHorizontalUrl", "horizontalUrl", "imageUrl", "coverVerticalUrl"]),
        year: year_raw.chars().take(4).collect(),
        rating: f64_of(&it["score"]),
        genres,
        description: first_str(it, &["introduction", "description", "synopsis"]),
        type_label: if category == 1 { "SERIES".into() } else { "FILM".into() },
        duration_secs: i64_of(&it["totalTime"]),
        country: {
            let mut c = str_list(&it["areaNameList"]);
            if c.is_empty() {
                c = str_list(&it["areaList"]);
            }
            c.join(", ")
        },
        languages: vec![],
    })
}

pub fn extract_items(data: &Value) -> Vec<Item> {
    let mut out = Vec::new();
    fn walk(v: &Value, out: &mut Vec<Item>, depth: usize) {
        if depth > 4 || out.len() > 200 {
            return;
        }
        match v {
            Value::Array(a) => {
                for x in a {
                    if let Some(item) = norm_lok(x) {
                        if !out.iter().any(|i: &Item| i.id == item.id) {
                            out.push(item);
                        }
                    } else {
                        walk(x, out, depth + 1);
                    }
                }
            }
            Value::Object(o) => {
                for key in ["searchResults", "results", "list", "records", "contentList", "recommendContentVOList", "likeList", "refList", "items", "data"] {
                    if let Some(x) = o.get(key) {
                        walk(x, out, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }
    walk(data, &mut out, 0);
    out
}

pub fn parse_home_sections(data: &Value, tabs: Vec<NavTab>) -> Catalog {
    let secs = data.get("recommendItems").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut hero = Vec::new();
    let mut sections = Vec::new();
    for (idx, sec) in secs.iter().enumerate() {
        let items: Vec<Item> = sec
            .get("recommendContentVOList")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(norm_lok).collect())
            .unwrap_or_default();
        let is_banner = s(&sec["homeSectionType"]) == "BANNER" || idx == 0;
        if is_banner && hero.is_empty() {
            hero = items.iter().take(8).cloned().collect();
            continue;
        }
        if !items.is_empty() {
            let title = first_str(sec, &["homeSectionName", "name", "title"]);
            sections.push(Section {
                title: if title.is_empty() { "Untukmu".into() } else { title },
                items,
            });
        }
    }
    Catalog { hero, sections, tabs }
}

pub fn parse_subtitles(v: Value) -> Vec<Subtitle> {
    let mut out = Vec::new();
    if let Some(a) = v.as_array() {
        for e in a {
            let url = first_str(e, &["url", "subtitleUrl", "subtitle_url", "link", "address", "fileUrl", "src"]);
            if url.starts_with("http") {
                out.push(Subtitle {
                    label: {
                        let l = first_str(e, &["language_name", "language", "lang", "languageAbbr", "title", "name", "label", "lanName"]);
                        if l.is_empty() { "Subtitle".into() } else { l }
                    },
                    lang: first_str(e, &["languageAbbr", "language_code", "lan", "lang", "language"]),
                    url,
                });
            }
        }
    }
    out
}

pub fn parse_episodes(v: Value) -> Vec<Episode> {
    let mut out = Vec::new();
    let arr = match &v {
        Value::Array(a) => a.clone(),
        Value::Object(_) => vec![v.clone()],
        _ => vec![],
    };
    for (i, ep) in arr.iter().enumerate() {
        let number = {
            let n = i64_of(&ep["seriesNo"]);
            if n > 0 { n } else { i as i64 + 1 }
        };
        let definitions = ep
            .get("definitionList")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .map(|d| (first_str(d, &["code", "definition"]), first_str(d, &["description", "label", "name"])))
                    .filter(|(c, _)| !c.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        out.push(Episode {
            id: first_str(ep, &["id", "episodeId"]),
            season: 1,
            number,
            title: first_str(ep, &["name", "title", "episodeName"]),
            duration_secs: i64_of(&ep["totalTime"]),
            thumb: first_str(ep, &["coverHorizontalUrl", "imageUrl", "cover", "thumbnail"]),
            definitions,
            subtitles: parse_subtitles(ep.get("subtitlingList").cloned().unwrap_or(Value::Null)),
        });
    }
    out.sort_by_key(|e| e.number);
    out
}

pub fn merge_episodes(detail_eps: Vec<Episode>, list_eps: Vec<Episode>) -> Vec<Episode> {
    let mut merged = detail_eps;
    for le in list_eps {
        if let Some(existing) = merged.iter_mut().find(|e| e.id == le.id && !le.id.is_empty()) {
            if existing.subtitles.is_empty() {
                existing.subtitles = le.subtitles.clone();
            }
            if existing.definitions.is_empty() {
                existing.definitions = le.definitions.clone();
            }
            if existing.thumb.is_empty() {
                existing.thumb = le.thumb.clone();
            }
        } else {
            merged.push(le);
        }
    }
    merged.sort_by_key(|e| e.number);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sign_helpers_match_python() {
        // ET: nilai query terurut kunci, kosong dibuang
        let q = vec![
            ("navigationId".to_string(), "1000004".to_string()),
            ("page".to_string(), "0".to_string()),
        ];
        assert_eq!(et(&q), "10000040");
        // IM/OC body login: kunci terurut loginType,param,pwd; string di-encode
        let body = json!({"param": "a@b.id", "pwd": "x y", "loginType": "email"});
        assert_eq!(im(Some(&body)), "emaila%40b.idx%20y");
        // AES ECB roundtrip
        let enc = aes_enc_b64("halo dunia", "0123456789abcdef");
        assert_eq!(aes_dec_b64(&enc, "0123456789abcdef").unwrap(), "halo dunia");
    }
    #[test]
    fn error_messages_indonesian_with_code() {
        assert!(loklok_error_message("A0400", "Enter at least 8 characters").contains("password"));
        assert!(loklok_error_message("A0400", "x").contains("A0400"));
        assert!(loklok_error_message("A0230", "").contains("belum login"));
        assert!(loklok_error_message("FDLSxl1000128", "").contains("membatasi"));
        assert_eq!(loklok_error_message("Z999", "Something odd"), "Something odd (kode Z999)");
    }
    #[test]
    fn extract_embedded_like_list() {
        // bentuk likeList bawaan detail (probe live 1 Jan 2027)
        let v = json!([{"id":"28","category":1,"name":"How much do you know in your dreams?","coverVerticalUrl":"https://img.netpop.app/x.jpg","score":4.1,"year":2007}]);
        let items = extract_items(&v);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "28");
        assert_eq!(items[0].category, 1);
    }
    #[test]
    fn norm_lok_jump_address() {
        let v = json!({"title":"X","imageUrl":"https://i/x.jpg","jumpAddress":"tiktik://jump/detail?id=21424&type=1"});
        let it = norm_lok(&v).unwrap();
        assert_eq!(it.id, "21424");
        assert_eq!(it.category, 1);
    }
}
