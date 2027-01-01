use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    MovieBox,
    LokLok,
}
impl Provider {
    pub fn label(&self) -> &'static str {
        match self {
            Provider::MovieBox => "MovieBox",
            Provider::LokLok => "LokLok",
        }
    }
    pub fn key(&self) -> &'static str {
        match self {
            Provider::MovieBox => "moviebox",
            Provider::LokLok => "loklok",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Item {
    pub provider: Provider,
    pub id: String,
    /// 0 = film, 1 = serial
    pub category: i64,
    pub title: String,
    pub poster: String,
    pub backdrop: String,
    pub year: String,
    pub rating: f64,
    pub genres: Vec<String>,
    pub description: String,
    pub type_label: String,
    pub duration_secs: i64,
    pub country: String,
    pub languages: Vec<String>,
}
impl Default for Provider {
    fn default() -> Self {
        Provider::MovieBox
    }
}
impl Item {
    pub fn fav_key(&self) -> String {
        format!("{}:{}:{}", self.provider.key(), self.id, self.category)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Default)]
pub struct NavTab {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub hero: Vec<Item>,
    pub sections: Vec<Section>,
    pub tabs: Vec<NavTab>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Subtitle {
    pub label: String,
    pub lang: String,
    pub url: String,
}

#[derive(Debug, Clone, Default)]
pub struct Episode {
    pub id: String,
    pub season: i64,
    pub number: i64,
    pub title: String,
    pub duration_secs: i64,
    pub thumb: String,
    /// kode definisi LokLok (GROOT_HD/GROOT_FD) atau label kualitas
    pub definitions: Vec<(String, String)>,
    pub subtitles: Vec<Subtitle>,
}

#[derive(Debug, Clone, Default)]
pub struct CastMember {
    pub name: String,
    pub role: String,
    pub image: String,
}

#[derive(Debug, Clone, Default)]
pub struct Detail {
    pub item: Item,
    pub episodes: Vec<Episode>,
    pub cast: Vec<CastMember>,
    pub recommendations: Vec<Item>,
    pub facts: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Dash,
    Hls,
    Mp4,
}

#[derive(Debug, Clone)]
pub struct PlayInfo {
    pub url: String,
    pub kind: StreamKind,
    pub headers: HashMap<String, String>,
    pub duration_secs: i64,
    pub codec: String,
    pub resolutions: Vec<String>,
    pub subtitles: Vec<Subtitle>,
    /// detik preview gratis (LokLok akun basic), 0 = penuh/tidak diketahui
    pub preview_secs: i64,
    pub quality_label: String,
}

#[derive(Debug, Clone)]
pub struct ApiError {
    pub message: String,
    pub code: Option<String>,
    pub status: u16,
}
impl ApiError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), code: None, status: 502 }
    }
    pub fn coded(message: impl Into<String>, code: impl Into<String>, status: u16) -> Self {
        Self { message: message.into(), code: Some(code.into()), status }
    }
    pub fn needs_login(&self) -> bool {
        self.code.as_deref() == Some("A0230") || self.status == 401
    }
}
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for ApiError {}
pub type ApiResult<T> = Result<T, ApiError>;

pub fn s(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(x) => x.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
pub fn f64_of(v: &serde_json::Value) -> f64 {
    v.as_f64().or_else(|| v.as_str().and_then(|x| x.parse().ok())).unwrap_or(0.0)
}
pub fn i64_of(v: &serde_json::Value) -> i64 {
    v.as_i64()
        .or_else(|| v.as_f64().map(|x| x as i64))
        .or_else(|| v.as_str().and_then(|x| x.parse::<f64>().ok()).map(|x| x as i64))
        .unwrap_or(0)
}
pub fn str_list(v: &serde_json::Value) -> Vec<String> {
    match v.as_array() {
        Some(a) => a
            .iter()
            .filter_map(|x| {
                if let Some(t) = x.as_str() {
                    Some(t.to_string())
                } else if let Some(n) = x.get("name").and_then(|n| n.as_str()) {
                    Some(n.to_string())
                } else {
                    None
                }
            })
            .filter(|x| !x.is_empty())
            .collect(),
        None => Vec::new(),
    }
}
