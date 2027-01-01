use crate::http;
use crate::loklok::parse_subtitles;
use crate::model::*;
use serde_json::Value;
use std::collections::HashMap;

pub const MB_BASE: &str = "https://moviebox-fastapi.vercel.app";

pub fn norm_mb(it: &Value) -> Option<Item> {
    let id = s(&it["subject_id"]);
    if id.is_empty() {
        return None;
    }
    let is_series = s(&it["type"]) == "series" || i64_of(&it["seasons"]) > 0;
    Some(Item {
        provider: Provider::MovieBox,
        id,
        category: if is_series { 1 } else { 0 },
        title: {
            let t = crate::loklok::first_str(it, &["title", "name"]);
            if t.is_empty() { "Tanpa Judul".into() } else { t }
        },
        poster: s(&it["poster"]),
        backdrop: s(&it["poster"]),
        year: s(&it["year"]),
        rating: f64_of(&it["rating"]),
        genres: str_list(&it["genre"]),
        description: s(&it["description"]),
        type_label: if is_series { "SERIES".into() } else { "FILM".into() },
        duration_secs: i64_of(&it["duration_seconds"]),
        country: s(&it["country"]),
        languages: str_list(&it["languages"]),
    })
}

fn mb_get(path: &str, pairs: &[(&str, String)]) -> ApiResult<Value> {
    let mut url = format!("{MB_BASE}{path}");
    if !pairs.is_empty() {
        url.push('?');
        url.push_str(&http::query_string(pairs));
    }
    http::get_json(&url)
}

fn items_of(v: &Value) -> Vec<Item> {
    let mut out = Vec::new();
    fn walk(v: &Value, out: &mut Vec<Item>, depth: usize) {
        if depth > 4 {
            return;
        }
        match v {
            Value::Array(a) => {
                for x in a {
                    if let Some(i) = norm_mb(x) {
                        if !out.iter().any(|y: &Item| y.id == i.id) {
                            out.push(i);
                        }
                    } else {
                        walk(x, out, depth + 1);
                    }
                }
            }
            Value::Object(o) => {
                for k in ["results", "items", "list", "data", "subjects"] {
                    if let Some(x) = o.get(k) {
                        walk(x, out, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }
    walk(v, &mut out, 0);
    out
}

pub fn catalog() -> ApiResult<Catalog> {
    let home = mb_get("/home", &[("page", "1".into()), ("safe_mode", "true".into()), ("limit_per_section", "20".into())])?;
    let secs = home.get("sections").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut hero = Vec::new();
    let mut sections = Vec::new();
    for (idx, sec) in secs.iter().enumerate() {
        let mut items = items_of(&sec["items"]);
        if items.is_empty() {
            items = items_of(&sec["results"]);
        }
        if items.is_empty() {
            if let Some(groups) = sec.get("groups").and_then(|g| g.as_array()) {
                for g in groups {
                    for i in items_of(&g["results"]) {
                        if !items.iter().any(|y| y.id == i.id) {
                            items.push(i);
                        }
                    }
                }
            }
        }
        let title = crate::loklok::first_str(sec, &["title", "name"]);
        let is_banner = s(&sec["type"]).to_lowercase().contains("banner")
            || title.to_lowercase().contains("banner")
            || idx == 0;
        if is_banner && hero.is_empty() && !items.is_empty() {
            hero = items.iter().take(8).cloned().collect();
            continue;
        }
        if !items.is_empty() {
            sections.push(Section {
                title: if title.is_empty() { "Rekomendasi".into() } else { title },
                items,
            });
        }
    }
    if hero.is_empty() && sections.is_empty() {
        return Err(ApiError::new("Katalog MovieBox kosong dari server."));
    }
    Ok(Catalog { hero, sections, tabs: vec![] })
}

pub fn search(keyword: &str) -> ApiResult<Vec<Item>> {
    let data = mb_get("/search", &[("query", keyword.into()), ("limit", "20".into())])?;
    Ok(items_of(&data))
}

pub fn popular() -> ApiResult<Vec<Item>> {
    let data = mb_get("/trending", &[("tab", "0".into()), ("page", "1".into()), ("limit", "24".into())])?;
    let items = items_of(&data);
    if !items.is_empty() {
        return Ok(items);
    }
    let cat = catalog()?;
    Ok(cat.sections.into_iter().next().map(|s| s.items).unwrap_or_default())
}

pub fn detail(id: &str) -> ApiResult<Detail> {
    let data = mb_get(
        "/item_details",
        &[("subject_id", id.into()), ("include_seasons", "true".into())],
    )?;
    let subject = data.get("item").cloned().or_else(|| data.get("subject").cloned()).unwrap_or_else(|| data.clone());
    let mut item = norm_mb(&subject).unwrap_or_default();
    item.provider = Provider::MovieBox;
    if item.id.is_empty() {
        item.id = id.to_string();
    }
    // episode dari struktur seasons
    let mut episodes = Vec::new();
    let seasons_v = subject
        .get("seasons")
        .cloned()
        .or_else(|| data.get("seasons").cloned())
        .unwrap_or(Value::Null);
    let season_list: Vec<Value> = if let Some(a) = seasons_v.get("seasons").and_then(|v| v.as_array()) {
        a.clone()
    } else if let Some(a) = seasons_v.as_array() {
        a.clone()
    } else {
        vec![]
    };
    for season in &season_list {
        let se = {
            let n = i64_of(&season["se"]);
            if n > 0 { n } else { 1 }
        };
        let max_ep = {
            let m = i64_of(&season["maxEp"]);
            if m > 0 { m } else { i64_of(&season["allEp"]) }
        };
        for ep in 1..=max_ep {
            episodes.push(Episode {
                id: format!("s{se}e{ep}"),
                season: se,
                number: ep,
                title: format!("Episode {ep}"),
                ..Default::default()
            });
        }
    }
    if item.category == 1 && episodes.is_empty() {
        episodes.push(Episode { id: "s1e1".into(), season: 1, number: 1, title: "Episode 1".into(), ..Default::default() });
    }
    let mut recommendations = Vec::new();
    if let Ok(rec) = mb_get("/recommend", &[("subject_id", id.into()), ("page", "1".into()), ("limit", "20".into())]) {
        recommendations = items_of(&rec);
    }
    let mut facts = vec![
        ("Sumber".into(), "MovieBox".into()),
        ("Tipe".into(), if item.category == 1 { "Serial".into() } else { "Film".into() }),
    ];
    if !item.year.is_empty() {
        facts.push(("Tahun".into(), item.year.clone()));
    }
    if item.duration_secs > 0 {
        facts.push(("Durasi".into(), format!("{} mnt", item.duration_secs / 60)));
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
    if !item.languages.is_empty() {
        facts.push(("Bahasa".into(), item.languages.join(", ")));
    }
    Ok(Detail { item, episodes, cast: vec![], recommendations, facts })
}

pub fn play(id: &str, season: i64, episode: i64) -> ApiResult<PlayInfo> {
    let data = mb_get(
        "/get_stream",
        &[
            ("subject_id", id.into()),
            ("season", season.to_string()),
            ("episode", episode.to_string()),
        ],
    )?;
    let url = s(&data["stream_url"]);
    if s(&data["status"]) != "success" || url.is_empty() {
        return Err(ApiError::new(
            data.get("message").and_then(|m| m.as_str()).unwrap_or("Stream MovieBox tidak tersedia").to_string(),
        ));
    }
    let duration = i64_of(&data["duration"]);
    // tolak decoy ~23 detik
    if duration > 0 && duration < 60 {
        return Err(ApiError::new("Sumber mengembalikan stream pratinjau pendek, bukan film penuh."));
    }
    let mut headers = HashMap::new();
    if let Some(h) = data.get("headers").and_then(|v| v.as_object()) {
        for (k, v) in h {
            headers.insert(k.clone(), s(v));
        }
    }
    if let Some(cookie) = data.get("cookie").and_then(|c| c.as_str()) {
        if !cookie.is_empty() {
            headers.entry("Cookie".into()).or_insert(cookie.to_string());
        }
    }
    let stype = s(&data["stream_type"]);
    let kind = if stype == "dash" || url.contains(".mpd") {
        StreamKind::Dash
    } else if stype == "hls" || url.contains(".m3u8") {
        StreamKind::Hls
    } else {
        StreamKind::Mp4
    };
    // subtitle dari download_links
    let mut subtitles = Vec::new();
    if let Ok(dl) = mb_get(
        "/get_download_links",
        &[
            ("subject_id", id.into()),
            ("season", season.to_string()),
            ("episode", episode.to_string()),
            ("limit", "10".into()),
        ],
    ) {
        if let Some(links) = dl.get("download_links").and_then(|v| v.as_array()) {
            for link in links {
                let entries = link
                    .get("all_subtitles")
                    .cloned()
                    .unwrap_or_else(|| link.get("subtitles").cloned().unwrap_or(Value::Null));
                subtitles = parse_subtitles(entries);
                if !subtitles.is_empty() {
                    break;
                }
            }
        }
    }
    if subtitles.is_empty() {
        let is_tv = season > 0 && episode > 0;
        subtitles = crate::mobile::captions(id, is_tv, season, episode);
    }
    let resolutions = match &data["resolutions"] {
        Value::Array(a) => a.iter().map(|r| s(r)).filter(|x| !x.is_empty()).collect(),
        _ => vec![],
    };
    Ok(PlayInfo {
        url,
        kind,
        headers,
        duration_secs: duration,
        codec: s(&data["codec"]),
        resolutions,
        subtitles,
        preview_secs: 0,
        quality_label: String::new(),
    })
}

pub fn health() -> bool {
    mb_get("/home", &[("page", "1".into()), ("limit_per_section", "1".into())]).is_ok()
}
