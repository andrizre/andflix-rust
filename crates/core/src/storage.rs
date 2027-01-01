use crate::model::Item;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HistoryEntry {
    pub item: Item,
    pub episode_label: String,
    pub position_secs: i64,
    pub duration_secs: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prefs {
    pub provider: String,
    pub quality: String,
    pub subtitle_lang: String,
    pub autoplay_next: bool,
    pub remember_position: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            provider: "moviebox".into(),
            quality: "GROOT_HD".into(),
            subtitle_lang: "in_id".into(),
            autoplay_next: true,
            remember_position: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Store {
    pub favorites: Vec<Item>,
    pub watchlist: Vec<Item>,
    pub history: Vec<HistoryEntry>,
    pub prefs: Prefs,
    pub device_id: String,
    /// JWT LokLok saja; password tidak pernah disimpan
    pub loklok_token: Option<String>,
    pub loklok_email_masked: Option<String>,
}

pub fn data_dir() -> PathBuf {
    if let Ok(x) = std::env::var("ANDFLIX_DATA_DIR") {
        return PathBuf::from(x);
    }
    #[cfg(target_os = "android")]
    {
        // diisi dari android_main lewat ANDFLIX_DATA_DIR; fallback tmp
        return PathBuf::from("/data/local/tmp/andflix");
    }
    #[cfg(not(target_os = "android"))]
    {
        if let Ok(x) = std::env::var("XDG_DATA_HOME") {
            return PathBuf::from(x).join("andflix");
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home).join(".local/share/andflix")
    }
}

impl Store {
    pub fn load() -> Self {
        let path = data_dir().join("store.json");
        let mut store: Store = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if store.device_id.len() < 16 {
            use rand::RngCore;
            let mut rnd = [0u8; 16];
            rand::thread_rng().fill_bytes(&mut rnd);
            store.device_id = rnd.iter().map(|b| format!("{b:02X}")).collect();
            store.save();
        }
        store
    }
    pub fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let tmp = dir.join("store.json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join("store.json"));
            }
        }
    }
    pub fn is_favorite(&self, item: &Item) -> bool {
        self.favorites.iter().any(|f| f.fav_key() == item.fav_key())
    }
    pub fn toggle_favorite(&mut self, item: &Item) -> bool {
        if self.is_favorite(item) {
            self.favorites.retain(|f| f.fav_key() != item.fav_key());
            self.save();
            false
        } else {
            self.favorites.insert(0, item.clone());
            self.save();
            true
        }
    }
    pub fn push_history(&mut self, item: Item, episode_label: String, position: i64, duration: i64) {
        self.history.retain(|h| !(h.item.fav_key() == item.fav_key() && h.episode_label == episode_label));
        self.history.insert(
            0,
            HistoryEntry {
                item,
                episode_label,
                position_secs: position,
                duration_secs: duration,
                updated_at: crate::http::now_ms() / 1000,
            },
        );
        self.history.truncate(100);
        self.save();
    }
    pub fn continue_watching(&self) -> Vec<HistoryEntry> {
        self.history
            .iter()
            .filter(|h| h.position_secs > 10 && (h.duration_secs == 0 || h.position_secs < h.duration_secs - 30))
            .cloned()
            .collect()
    }
    pub fn clear_local(&mut self) {
        let device = self.device_id.clone();
        *self = Store::default();
        self.device_id = device;
        self.save();
    }
}

pub fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((user, domain)) => {
            let head: String = user.chars().take(2).collect();
            format!("{head}***@{domain}")
        }
        None => "***".into(),
    }
}
