use andflix_core::model::*;
use andflix_core::{loklok::LokLokClient, moviebox, proxy, storage::mask_email, Store};
use slint::{Image, ModelRc, SharedPixelBuffer, SharedString, Timer, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

slint::include_modules!();

/// Lebar backdrop hero/detail: Android 720 cukup (portrait), desktop 960.
#[cfg(target_os = "android")]
const HERO_WIDTH: u32 = 720;
#[cfg(not(target_os = "android"))]
const HERO_WIDTH: u32 = 960;

enum Event {
    Catalog(Provider, Result<Catalog, ApiError>),
    Search(Provider, String, Result<Vec<Item>, ApiError>),
    Popular(Provider, Result<Vec<Item>, ApiError>),
    Detail(Result<Box<Detail>, ApiError>),
    PlayReady(Result<Box<PlayInfo>, ApiError>),
    Login(Result<String, ApiError>),
    Poster(String, Option<(u32, u32, Vec<u8>)>),
    SourceStatus(String),
    PlayerEvent(i32, i64, i64, String),
}

struct State {
    store: Store,
    lok: Arc<LokLokClient>,
    provider: Provider,
    catalogs: HashMap<Provider, Catalog>,
    hero_index: usize,
    search_items: Vec<Item>,
    popular_items: Vec<Item>,
    detail: Option<Detail>,
    prev_page: i32,
    play_item: Option<Item>,
    play_episode: Option<Episode>,
    play_info: Option<PlayInfo>,
    posters: HashMap<String, Image>,
    poster_pending: HashSet<String>,
    poster_dirty: bool,
    poster_failed: HashMap<String, std::time::Instant>,
    last_poster_refresh: Option<std::time::Instant>,
    login_in_flight: bool,
    tx: mpsc::Sender<Event>,
}

impl State {
    fn card(&mut self, item: &Item) -> CardData {
        self.card_progress(item, 0.0, "")
    }
    fn card_prio(&mut self, item: &Item, prio: u8) -> CardData {
        let poster = self.poster_image_prio(&item.poster, 304, prio);
        CardData {
            title: item.title.clone().into(),
            year: item.year.clone().into(),
            tag: item.type_label.clone().into(),
            rating: if item.rating > 0.0 { format!("{:.1}", item.rating).into() } else { "".into() },
            poster,
            provider: if item.provider == Provider::MovieBox { 0 } else { 1 },
            id: item.id.clone().into(),
            category: item.category as i32,
            progress: 0.0,
            episode_label: "".into(),
        }
    }
    fn card_progress(&mut self, item: &Item, progress: f32, ep_label: &str) -> CardData {
        let poster = self.poster_image_prio(&item.poster, 304, 5);
        CardData {
            title: item.title.clone().into(),
            year: item.year.clone().into(),
            tag: item.type_label.clone().into(),
            rating: if item.rating > 0.0 { format!("{:.1}", item.rating).into() } else { "".into() },
            poster,
            provider: if item.provider == Provider::MovieBox { 0 } else { 1 },
            id: item.id.clone().into(),
            category: item.category as i32,
            progress,
            episode_label: ep_label.to_string().into(),
        }
    }
    fn poster_image(&mut self, url: &str, width: u32) -> Image {
        self.poster_image_prio(url, width, 0)
    }
    fn poster_image_prio(&mut self, url: &str, width: u32, prio: u8) -> Image {
        if url.is_empty() {
            return Image::default();
        }
        let key = format!("{url}@{width}");
        if let Some(img) = self.posters.get(&key) {
            return img.clone();
        }
        let recently_failed = self
            .poster_failed
            .get(&key)
            .map(|t| t.elapsed() < Duration::from_secs(60))
            .unwrap_or(false);
        if !recently_failed && !self.poster_pending.contains(&key) {
            self.poster_pending.insert(key.clone());
            poster_enqueue(prio, key, url.to_string(), width, self.tx.clone());
        }
        Image::default()
    }

    /// Gambar hero/detail: backdrop asli bila sudah tiba; selama menunggu,
    /// tampilkan poster kecil yang sudah ter-cache daripada layar hitam.
    fn backdrop_image(&mut self, item: &Item) -> Image {
        let backdrop_url = if item.backdrop.is_empty() { &item.poster } else { &item.backdrop };
        let img = self.poster_image_prio(backdrop_url, HERO_WIDTH, 0);
        if img.size().width > 0 {
            return img;
        }
        // poster kartu (304) biasanya sudah tiba lebih dulu
        let small = self.poster_image_prio(&item.poster, 304, 1);
        if small.size().width > 0 {
            return small;
        }
        img
    }
    fn sections_model(&mut self, sections: &[Section]) -> ModelRc<SectionData> {
        let mut out = Vec::new();
        for (si, sec) in sections.iter().enumerate() {
            let base = if si == 0 { 1u8 } else if si == 1 { 2 } else if si < 4 { 4 } else { 9 };
            let cards: Vec<CardData> = sec
                .items
                .iter()
                .enumerate()
                .map(|(ii, i)| self.card_prio(i, if ii < 6 { base } else { base.saturating_add(3) }))
                .collect();
            out.push(SectionData {
                title: sec.title.clone().into(),
                cards: ModelRc::new(VecModel::from(cards)),
            });
        }
        ModelRc::new(VecModel::from(out))
    }
}

struct PosterJob {
    prio: u8,
    seq: u64,
    key: String,
    url: String,
    width: u32,
    reply: mpsc::Sender<Event>,
}
impl PartialEq for PosterJob {
    fn eq(&self, other: &Self) -> bool { self.prio == other.prio && self.seq == other.seq }
}
impl Eq for PosterJob {}
impl PartialOrd for PosterJob {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(other)) }
}
impl Ord for PosterJob {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // BinaryHeap = max-heap; balik agar prio kecil + seq kecil keluar dulu
        other.prio.cmp(&self.prio).then(other.seq.cmp(&self.seq))
    }
}

fn poster_enqueue(prio: u8, key: String, url: String, width: u32, reply: mpsc::Sender<Event>) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let (queue, cond) = poster_queue();
    let job = PosterJob { prio, seq: SEQ.fetch_add(1, Ordering::Relaxed), key, url, width, reply };
    queue.lock().unwrap().push(job);
    cond.notify_one();
}

fn poster_queue() -> &'static (Mutex<std::collections::BinaryHeap<PosterJob>>, std::sync::Condvar) {
    static QUEUE: std::sync::OnceLock<(Mutex<std::collections::BinaryHeap<PosterJob>>, std::sync::Condvar)> =
        std::sync::OnceLock::new();
    QUEUE.get_or_init(|| {
        // 8 worker paralel, satu ureq Agent bersama (keep-alive koneksi CDN)
        for _ in 0..8 {
            std::thread::spawn(move || loop {
                let job = {
                    let (queue, cond) = poster_queue();
                    let mut q = queue.lock().unwrap();
                    loop {
                        if let Some(job) = q.pop() {
                            break job;
                        }
                        q = cond.wait(q).unwrap();
                    }
                };
                let result = fetch_poster(&job.url, job.width);
                let _ = job.reply.send(Event::Poster(job.key, result));
            });
        }
        (Mutex::new(std::collections::BinaryHeap::new()), std::sync::Condvar::new())
    })
}

/// URL poster ukuran tampil dari CDN (terukur: antrean 170 MB -> ~4 MB).
/// MovieBox aoneroom = Aliyun OSS; LokLok netpop = Qiniu. Query tak dikenal
/// di netpop justru mengembalikan gambar lebih besar — jangan asal tambah.
fn poster_url(url: &str, width: u32) -> String {
    let w = width.min(1280);
    if url.contains("aoneroom.com") {
        let sep = if url.contains('?') { "&" } else { "?" };
        format!("{url}{sep}x-oss-process=image/resize,w_{w}/quality,q_80/format,webp")
    } else if url.contains("netpop.app") && !url.contains('?') {
        format!("{url}?imageView2/2/w/{w}/format/webp/q/80")
    } else {
        url.to_string()
    }
}

fn fetch_poster(url: &str, width: u32) -> Option<(u32, u32, Vec<u8>)> {
    let cache_dir = andflix_core::storage::data_dir().join("posters");
    let _ = std::fs::create_dir_all(&cache_dir);
    let hash = {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut h = DefaultHasher::new();
        url.hash(&mut h);
        format!("{:x}", h.finish())
    };
    let cache_path = cache_dir.join(format!("{hash}-{width}.jpg"));
    let bytes = if let Ok(b) = std::fs::read(&cache_path) {
        b
    } else {
        let mut headers = HashMap::new();
        headers.insert("User-Agent".into(), andflix_core::http::UA.into());
        headers.insert(
            "Referer".into(),
            if url.contains("netpop") { "https://www.loklok.fun/".into() } else { "https://moviebox.ph/".into() },
        );
        let small = poster_url(url, width);
        let mut got = andflix_core::http::fetch_bytes_shared(&small, &headers).ok();
        if got.as_ref().map(|(b, _, st)| *st >= 400 || b.len() < 100).unwrap_or(true) && small != url {
            // transform ditolak CDN: sekali fallback URL asli
            got = andflix_core::http::fetch_bytes_shared(url, &headers).ok();
        }
        let (b, _, status) = got?;
        if status >= 400 || b.len() < 100 {
            return None;
        }
        b
    };
    let img = match image::load_from_memory(&bytes) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("[poster] decode gagal {url}: {e}");
            return None;
        }
    };
    let img = if img.width() > width {
        img.thumbnail(width, width * 3)
    } else {
        img
    };
    // simpan hasil resize sebagai JPEG kecil di cache: kunjungan berikutnya
    // decode gambar kecil, bukan poster asli ukuran penuh.
    {
        let mut buf: Vec<u8> = Vec::new();
        let rgb = img.to_rgb8();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 80);
        if enc.encode_image(&rgb).is_ok() && !buf.is_empty() {
            let _ = std::fs::write(&cache_path, &buf);
        }
    }
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw()))
}

/// Batasi cache poster disk ~96 MB (hapus tertua dulu).
fn prune_poster_cache() {
    let dir = andflix_core::storage::data_dir().join("posters");
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
    let mut total: u64 = 0;
    for e in rd.flatten() {
        if let Ok(m) = e.metadata() {
            total += m.len();
            files.push((m.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH), m.len(), e.path()));
        }
    }
    if total <= 96 * 1024 * 1024 {
        return;
    }
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= 96 * 1024 * 1024 {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

fn refresh_home(ui: &MainWindow, st: &mut State) {
    ui.set_provider(if st.provider == Provider::MovieBox { 0 } else { 1 });
    if let Some(cat) = st.catalogs.get(&st.provider).cloned() {
        let hero_items = cat.hero.clone();
        if !hero_items.is_empty() {
            let idx = st.hero_index % hero_items.len();
            let hero = &hero_items[idx];
            ui.set_hero_title(hero.title.clone().into());
            ui.set_hero_meta(
                format!(
                    "{} · {}",
                    hero.year,
                    if hero.duration_secs > 0 {
                        format!("{} mnt", hero.duration_secs / 60)
                    } else {
                        hero.genres.join(", ")
                    }
                )
                .into(),
            );
            ui.set_hero_desc(hero.description.clone().into());
            ui.set_hero_rating(if hero.rating > 0.0 { format!("{:.1}", hero.rating).into() } else { "".into() });
            ui.set_hero_tag(hero.type_label.clone().into());
            ui.set_hero_index(idx as i32);
            ui.set_hero_count(hero_items.len() as i32);
            let img = st.backdrop_image(hero);
            if std::env::var("ANDFLIX_DEBUG_POSTER").is_ok() {
                eprintln!("[hero] idx={idx} title={} img={}x{}", hero.title, img.size().width, img.size().height);
            }
            ui.set_hero_image(img);
            // prefetch SATU hero berikutnya saja, prioritas di bawah kartu:
            // prefetch semua hero memblokir worker dari poster yang terlihat.
            if hero_items.len() > 1 {
                let h = &hero_items[(idx + 1) % hero_items.len()];
                let _ = st.poster_image_prio(
                    if h.backdrop.is_empty() { &h.poster } else { &h.backdrop },
                    HERO_WIDTH,
                    6,
                );
            }
        }
        // Lanjutkan Menonton + Daftar Saya di atas katalog
        let mut sections: Vec<Section> = Vec::new();
        let cont = st.store.continue_watching();
        if !cont.is_empty() {
            sections.push(Section {
                title: "Lanjutkan Menonton".into(),
                items: cont.iter().map(|h| h.item.clone()).collect(),
            });
        }
        if !st.store.favorites.is_empty() {
            sections.push(Section {
                title: "Daftar Saya".into(),
                items: st.store.favorites.iter().take(20).cloned().collect(),
            });
        }
        sections.extend(cat.sections.iter().cloned());
        let model = st.sections_model(&sections);
        ui.set_sections(model);
    }
}

fn refresh_library(ui: &MainWindow, st: &mut State) {
    let mut sections: Vec<SectionData> = Vec::new();
    let cont = st.store.continue_watching();
    if !cont.is_empty() {
        let cards: Vec<CardData> = cont
            .iter()
            .map(|h| {
                let p = if h.duration_secs > 0 {
                    (h.position_secs as f32 / h.duration_secs as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                st.card_progress(&h.item, p, &h.episode_label)
            })
            .collect();
        sections.push(SectionData { title: "Lanjutkan Menonton".into(), cards: ModelRc::new(VecModel::from(cards)) });
    }
    if !st.store.favorites.is_empty() {
        let cards: Vec<CardData> = st.store.favorites.clone().iter().map(|i| st.card(i)).collect();
        sections.push(SectionData { title: "Daftar Saya".into(), cards: ModelRc::new(VecModel::from(cards)) });
    }
    if !st.store.history.is_empty() {
        let cards: Vec<CardData> = st
            .store
            .history
            .clone()
            .iter()
            .map(|h| st.card_progress(&h.item, 0.0, &h.episode_label))
            .collect();
        sections.push(SectionData { title: "Riwayat".into(), cards: ModelRc::new(VecModel::from(cards)) });
    }
    ui.set_library_sections(ModelRc::new(VecModel::from(sections)));
}

fn refresh_account(ui: &MainWindow, st: &State) {
    let logged = st.lok.logged_in();
    ui.set_logged_in(logged);
    ui.set_account_status(
        if logged {
            format!(
                "Terhubung sebagai {}. Katalog, detail, dan playback LokLok aktif.",
                st.store.loklok_email_masked.clone().unwrap_or_else(|| "akun LokLok".into())
            )
        } else {
            "Belum ada akun tersambung. Katalog LokLok bisa dijelajahi sebagai tamu; playback wajib login.".into()
        }
        .into(),
    );
}

fn load_catalog(ui: &MainWindow, st: &mut State, force: bool) {
    if !force && st.catalogs.contains_key(&st.provider) {
        refresh_home(ui, st);
        return;
    }
    ui.set_loading(true);
    ui.set_error("".into());
    let tx = st.tx.clone();
    let provider = st.provider;
    let lok = st.lok.clone();
    std::thread::spawn(move || {
        let result = match provider {
            Provider::MovieBox => moviebox::catalog(),
            Provider::LokLok => lok.catalog(),
        };
        let _ = tx.send(Event::Catalog(provider, result));
    });
}

fn open_detail(ui: &MainWindow, st: &mut State, item: Item) {
    st.prev_page = ui.get_page();
    ui.set_page(5);
    ui.set_loading(true);
    ui.set_detail_title(item.title.clone().into());
    ui.set_detail_provider(item.provider.label().into());
    ui.set_detail_tag(item.type_label.clone().into());
    ui.set_detail_rating(if item.rating > 0.0 { format!("{:.1}", item.rating).into() } else { "".into() });
    ui.set_detail_meta(format!("{} · {}", item.year, item.genres.join(", ")).into());
    ui.set_detail_desc(item.description.clone().into());
    ui.set_detail_is_fav(st.store.is_favorite(&item));
    let img = st.backdrop_image(&item);
    ui.set_detail_backdrop(img);
    ui.set_detail_episodes(ModelRc::new(VecModel::from(Vec::<EpisodeData>::new())));
    ui.set_detail_facts(ModelRc::new(VecModel::from(Vec::<FactData>::new())));
    ui.set_detail_recs(ModelRc::new(VecModel::from(Vec::<CardData>::new())));
    ui.set_detail_cast(ModelRc::new(VecModel::from(Vec::<CastData>::new())));
    let tx = st.tx.clone();
    let lok = st.lok.clone();
    std::thread::spawn(move || {
        let result = match item.provider {
            Provider::MovieBox => moviebox::detail(&item.id),
            Provider::LokLok => lok.detail(&item.id, item.category),
        }
        .map(Box::new);
        let _ = tx.send(Event::Detail(result));
    });
}

fn start_play(ui: &MainWindow, st: &mut State, episode: Option<Episode>) {
    let Some(detail) = st.detail.clone() else { return };
    let item = detail.item.clone();
    st.play_item = Some(item.clone());
    st.play_episode = episode.clone();
    st.play_info = None;
    ui.set_page(6);
    ui.set_loading(true);
    ui.set_player_status("Menyiapkan stream asli dari provider…".into());
    let ep_label = episode
        .as_ref()
        .map(|e| {
            if item.category == 1 {
                format!("S{} E{}", e.season, e.number)
            } else {
                String::new()
            }
        })
        .unwrap_or_default();
    ui.set_player_title(
        if ep_label.is_empty() { item.title.clone() } else { format!("{} — {}", item.title, ep_label) }.into(),
    );
    ui.set_player_info(format!("{} · {}", item.provider.label(), item.year).into());
    ui.set_player_preview(false);
    let img = st.backdrop_image(&item);
    ui.set_player_backdrop(img);
    // pilihan kualitas
    let qualities: Vec<SharedString> = match item.provider {
        Provider::LokLok => {
            let defs = episode.as_ref().map(|e| e.definitions.clone()).unwrap_or_default();
            if defs.is_empty() {
                vec!["HD (GROOT_HD)".into(), "FD (GROOT_FD)".into()]
            } else {
                defs.iter()
                    .map(|(code, label)| {
                        if label.is_empty() { code.clone().into() } else { format!("{label} ({code})").into() }
                    })
                    .collect()
            }
        }
        Provider::MovieBox => vec!["Otomatis (representasi DASH)".into()],
    };
    ui.set_player_qualities(ModelRc::new(VecModel::from(qualities)));
    ui.set_player_quality_index(0);
    ui.set_player_subtitles(ModelRc::new(VecModel::from(vec![SharedString::from("Memuat…")])));
    ui.set_player_subtitle_index(0);

    let tx = st.tx.clone();
    let lok = st.lok.clone();
    let quality_pref = st.store.prefs.quality.clone();
    std::thread::spawn(move || {
        let result = match item.provider {
            Provider::MovieBox => {
                let (se, ep) = episode.as_ref().map(|e| (e.season, e.number)).unwrap_or((0, 0));
                moviebox::play(&item.id, se, ep)
            }
            Provider::LokLok => {
                let ep_id = episode.as_ref().map(|e| e.id.clone()).unwrap_or_default();
                let def = episode
                    .as_ref()
                    .and_then(|e| e.definitions.first().map(|(c, _)| c.clone()))
                    .unwrap_or(quality_pref);
                lok.play(&item.id, item.category, &ep_id, &def)
            }
        }
        .map(Box::new);
        let _ = tx.send(Event::PlayReady(result));
    });
}

fn launch_player(
    url: &str,
    subtitle_url: Option<&str>,
    subtitle_lang: &str,
    title: &str,
    kind: &StreamKind,
    start_secs: i64,
    external: bool,
    tx: mpsc::Sender<Event>,
) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        if external {
            return crate::android_player::open_external(url, title);
        }
        let mime = match kind {
            StreamKind::Dash => "application/dash+xml",
            StreamKind::Hls => "application/x-mpegURL",
            StreamKind::Mp4 => "video/mp4",
        };
        return crate::android_player::play_embedded(url, mime, subtitle_url, subtitle_lang, title, start_secs * 1000);
    }
    #[cfg(not(target_os = "android"))]
    {
        // utamakan mpv, fallback ffplay
        if which("mpv") {
            let sock = std::env::temp_dir().join(format!("andflix-mpv-{}.sock", std::process::id()));
            let _ = std::fs::remove_file(&sock);
            let mut cmd = std::process::Command::new("mpv");
            cmd.arg(format!("--force-media-title={title}"));
            cmd.arg(format!("--input-ipc-server={}", sock.display()));
            if start_secs > 0 {
                cmd.arg(format!("--start={start_secs}"));
            }
            if let Some(sub) = subtitle_url {
                cmd.arg(format!("--sub-file={sub}"));
            }
            cmd.arg(url);
            let mut child = cmd.spawn().map_err(|e| format!("Gagal menjalankan mpv: {e}"))?;
            // Baca posisi dari IPC mpv untuk Lanjutkan Menonton.
            std::thread::spawn(move || {
                use std::io::{BufRead, BufReader, Write};
                let mut last_pos = 0i64;
                let mut last_dur = 0i64;
                for _ in 0..7200 {
                    std::thread::sleep(Duration::from_secs(5));
                    if let Ok(Some(_)) = child.try_wait() {
                        break;
                    }
                    if let Ok(mut stream) = std::os::unix::net::UnixStream::connect(&sock) {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut reader = BufReader::new(stream.try_clone().unwrap());
                        for prop in ["time-pos", "duration"] {
                            let _ = writeln!(stream, "{{\"command\":[\"get_property\",\"{prop}\"]}}");
                            let mut line = String::new();
                            if reader.read_line(&mut line).is_ok() {
                                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                                    if let Some(n) = v.get("data").and_then(|d| d.as_f64()) {
                                        if prop == "time-pos" {
                                            last_pos = n as i64;
                                        } else {
                                            last_dur = n as i64;
                                        }
                                    }
                                }
                            }
                        }
                        if last_pos > 0 {
                            let _ = tx.send(Event::PlayerEvent(1, last_pos * 1000, last_dur * 1000, String::new()));
                        }
                    }
                }
                let _ = tx.send(Event::PlayerEvent(4, last_pos * 1000, last_dur * 1000, String::new()));
            });
            return Ok("Memutar dengan mpv. Posisi tersimpan otomatis.".into());
        }
        if which("ffplay") {
            let mut cmd = std::process::Command::new("ffplay");
            cmd.args(["-autoexit", "-window_title", title]);
            if let Some(sub) = subtitle_url {
                cmd.args(["-vf", &format!("subtitles='{sub}'")]);
            }
            cmd.arg(url);
            cmd.spawn().map_err(|e| format!("Gagal menjalankan ffplay: {e}"))?;
            return Ok("Memutar dengan ffplay. Kontrol ada di jendela ffplay.".into());
        }
        Err("Player native tidak ditemukan. Pasang mpv (disarankan) atau ffmpeg/ffplay, lalu coba lagi.".into())
    }
}

#[cfg(not(target_os = "android"))]
fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|p| p.join(name).is_file()))
        .unwrap_or(false)
}

fn refresh_poster_page(ui: &MainWindow, st: &mut State) {
    match ui.get_page() {
        0 => refresh_home(ui, st),
        1 => {
            let cards: Vec<CardData> = st.search_items.clone().iter().map(|i| st.card(i)).collect();
            ui.set_search_results(ModelRc::new(VecModel::from(cards)));
        }
        2 => {
            let cards: Vec<CardData> = st.popular_items.clone().iter().map(|i| st.card(i)).collect();
            ui.set_popular(ModelRc::new(VecModel::from(cards)));
        }
        3 => refresh_library(ui, st),
        5 => {
            if let Some(d) = st.detail.clone() {
                let img = st.backdrop_image(&d.item);
                ui.set_detail_backdrop(img);
                let recs: Vec<CardData> = d.recommendations.iter().map(|i| st.card(i)).collect();
                ui.set_detail_recs(ModelRc::new(VecModel::from(recs)));
            }
        }
        _ => {}
    }
}

pub fn run() {
    let ui = MainWindow::new().expect("buat jendela utama");
    // QA: ANDFLIX_WINDOW=412x915 memaksa ukuran jendela logis (uji portrait mobile)
    if let Ok(spec) = std::env::var("ANDFLIX_WINDOW") {
        if let Some((w, h)) = spec.split_once('x') {
            if let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>()) {
                ui.window().set_size(slint::LogicalSize::new(w, h));
            }
        }
    }
    if let Ok(page) = std::env::var("ANDFLIX_PAGE") {
        if let Ok(page) = page.parse::<i32>() {
            ui.set_page(page);
        }
    }
    let store = Store::load();
    let provider = if store.prefs.provider == "loklok" { Provider::LokLok } else { Provider::MovieBox };
    let lok = Arc::new(LokLokClient::new(store.device_id.clone(), store.loklok_token.clone()));
    let (tx, rx) = mpsc::channel::<Event>();
    let rx = Arc::new(Mutex::new(rx));
    let state = Rc::new(RefCell::new(State {
        store,
        lok,
        provider,
        catalogs: HashMap::new(),
        hero_index: 0,
        search_items: vec![],
        popular_items: vec![],
        detail: None,
        prev_page: 0,
        play_item: None,
        play_episode: None,
        play_info: None,
        posters: HashMap::new(),
        poster_pending: HashSet::new(),
        poster_dirty: false,
        poster_failed: HashMap::new(),
        last_poster_refresh: None,
        login_in_flight: false,
        tx,
    }));

    {
        let st = state.borrow();
        ui.set_autoplay_next(st.store.prefs.autoplay_next);
        ui.set_remember_position(st.store.prefs.remember_position);
        ui.set_quality_index(if st.store.prefs.quality == "GROOT_FD" { 1 } else { 0 });
        ui.set_subtitle_index(match st.store.prefs.subtitle_lang.as_str() {
            "en" => 1,
            "off" => 2,
            _ => 0,
        });
        refresh_account(&ui, &st);
    }
    std::thread::spawn(prune_poster_cache);
    load_catalog(&ui, &mut state.borrow_mut(), false);

    // ---- callbacks ----
    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_nav(move |page| {
        let ui = weak.unwrap();
        ui.set_page(page);
        ui.set_error("".into());
        let mut st = st.borrow_mut();
        match page {
            0 => load_catalog(&ui, &mut st, false),
            2 => {
                ui.set_loading(true);
                let tx = st.tx.clone();
                let provider = st.provider;
                let lok = st.lok.clone();
                std::thread::spawn(move || {
                    let result = match provider {
                        Provider::MovieBox => moviebox::popular(),
                        Provider::LokLok => lok.popular(),
                    };
                    let _ = tx.send(Event::Popular(provider, result));
                });
            }
            3 => refresh_library(&ui, &mut st),
            4 => {
                refresh_account(&ui, &st);
                let tx = st.tx.clone();
                let lok_logged = st.lok.logged_in();
                std::thread::spawn(move || {
                    let mb = if moviebox::health() { "MovieBox: terhubung" } else { "MovieBox: tidak terjangkau" };
                    let lok = if lok_logged { "LokLok: akun tersambung" } else { "LokLok: mode tamu (playback wajib login)" };
                    let _ = tx.send(Event::SourceStatus(format!("{mb}\n{lok}")));
                });
            }
            _ => {}
        }
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_switch_provider(move |p| {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        st.provider = if p == 1 { Provider::LokLok } else { Provider::MovieBox };
        st.hero_index = 0;
        st.store.prefs.provider = st.provider.key().into();
        st.store.save();
        if ui.get_page() == 0 {
            load_catalog(&ui, &mut st, false);
        } else {
            ui.set_provider(p);
        }
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_hero_open(move || {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        if let Some(cat) = st.catalogs.get(&st.provider) {
            if !cat.hero.is_empty() {
                let item = cat.hero[st.hero_index % cat.hero.len()].clone();
                open_detail(&ui, &mut st, item);
            }
        }
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_hero_dot(move |i| {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        st.hero_index = i.max(0) as usize;
        refresh_home(&ui, &mut st);
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_card_open(move |card| {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        // cari item lengkap dari data yang ada
        let provider = if card.provider == 1 { Provider::LokLok } else { Provider::MovieBox };
        let mut found: Option<Item> = None;
        if let Some(cat) = st.catalogs.get(&provider) {
            found = cat
                .hero
                .iter()
                .chain(cat.sections.iter().flat_map(|s| s.items.iter()))
                .find(|i| i.id == card.id.as_str())
                .cloned();
        }
        if found.is_none() {
            found = st
                .search_items
                .iter()
                .chain(st.popular_items.iter())
                .find(|i| i.id == card.id.as_str() && i.provider == provider)
                .cloned();
        }
        if found.is_none() {
            found = st
                .store
                .favorites
                .iter()
                .chain(st.store.history.iter().map(|h| &h.item))
                .find(|i| i.id == card.id.as_str() && i.provider == provider)
                .cloned();
        }
        if found.is_none() {
            if let Some(d) = &st.detail {
                found = d.recommendations.iter().find(|i| i.id == card.id.as_str()).cloned();
            }
        }
        let item = found.unwrap_or(Item {
            provider,
            id: card.id.to_string(),
            category: card.category as i64,
            title: card.title.to_string(),
            year: card.year.to_string(),
            type_label: card.tag.to_string(),
            ..Default::default()
        });
        open_detail(&ui, &mut st, item);
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_search_submit(move || {
        let ui = weak.unwrap();
        let query = ui.get_search_query().to_string();
        if query.trim().is_empty() {
            return;
        }
        ui.set_loading(true);
        ui.set_search_info(format!("Mencari “{query}” di {}…", st.borrow().provider.label()).into());
        let (tx, provider, lok) = {
            let st = st.borrow();
            (st.tx.clone(), st.provider, st.lok.clone())
        };
        std::thread::spawn(move || {
            let result = match provider {
                Provider::MovieBox => moviebox::search(&query),
                Provider::LokLok => lok.search(&query),
            };
            let _ = tx.send(Event::Search(provider, query, result));
        });
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_back(move || {
        let ui = weak.unwrap();
        let page = ui.get_page();
        if page == 6 {
            ui.set_page(5);
        } else {
            ui.set_page(st.borrow().prev_page);
        }
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_retry(move || {
        let ui = weak.unwrap();
        load_catalog(&ui, &mut st.borrow_mut(), true);
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_detail_play(move || {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        let episode = st.detail.as_ref().and_then(|d| d.episodes.first().cloned());
        start_play(&ui, &mut st, episode);
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_episode_play(move |i| {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        let episode = st.detail.as_ref().and_then(|d| d.episodes.get(i.max(0) as usize).cloned());
        start_play(&ui, &mut st, episode);
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_fav(move || {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        if let Some(item) = st.detail.as_ref().map(|d| d.item.clone()) {
            let now = st.store.toggle_favorite(&item);
            ui.set_detail_is_fav(now);
            ui.set_status(if now { "Ditambah ke Daftar Saya".into() } else { "Dihapus dari Daftar Saya".into() });
        }
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_login(move || {
        let ui = weak.unwrap();
        let email = ui.get_login_email().to_string();
        let password = ui.get_login_password().to_string();
        if st.borrow().login_in_flight {
            return;
        }
        if email.trim().is_empty() || password.is_empty() {
            ui.set_login_status("Isi email dan password LokLok dulu.".into());
            return;
        }
        st.borrow_mut().login_in_flight = true;
        ui.set_login_loading(true);
        ui.set_login_status("Menghubungi LokLok… (maks. 20 detik)".into());
        let (tx, lok) = {
            let st = st.borrow();
            (st.tx.clone(), st.lok.clone())
        };
        std::thread::spawn(move || {
            let result = lok.login(email.trim(), &password).map(|_| email.trim().to_string());
            let _ = tx.send(Event::Login(result));
        });
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_logout(move || {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        st.lok.set_token(None);
        st.store.loklok_token = None;
        st.store.loklok_email_masked = None;
        st.store.save();
        refresh_account(&ui, &st);
        ui.set_login_status("Sudah keluar dari akun LokLok.".into());
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_clear_data(move || {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        st.store.clear_local();
        st.lok.set_token(None);
        refresh_account(&ui, &st);
        refresh_library(&ui, &mut st);
        ui.set_status("Data lokal dihapus.".into());
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_settings_changed(move || {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        st.store.prefs.autoplay_next = ui.get_autoplay_next();
        st.store.prefs.remember_position = ui.get_remember_position();
        st.store.prefs.quality = if ui.get_quality_index() == 1 { "GROOT_FD".into() } else { "GROOT_HD".into() };
        st.store.prefs.subtitle_lang = match ui.get_subtitle_index() {
            1 => "en".into(),
            2 => "off".into(),
            _ => "in_id".into(),
        };
        st.store.save();
    });

    let weak = ui.as_weak();
    let st = state.clone();
    let play_handler = std::rc::Rc::new({
        let weak = weak.clone();
        let st = st.clone();
        move |external: bool| {
        let ui = weak.unwrap();
        let mut st = st.borrow_mut();
        let Some(info) = st.play_info.clone() else {
            ui.set_player_status("Stream belum siap. Tunggu sebentar lalu coba lagi.".into());
            return;
        };
        // subtitle terpilih: indeks 0 = Mati, berikutnya daftar subtitle
        let sub_idx = ui.get_player_subtitle_index();
        let subtitle = if sub_idx > 0 {
            info.subtitles.get((sub_idx - 1) as usize)
        } else {
            None
        };
        let (url, sub_url) = proxy::register_play(&info, subtitle);
        let title = ui.get_player_title().to_string();
        // bahasa subtitle terpilih (dari preferensi Pengaturan) untuk player
        let subtitle_lang = subtitle
            .map(|s| {
                let l = s.lang.to_lowercase();
                if l.starts_with("in") || l.starts_with("id") {
                    "id".to_string()
                } else if l.starts_with("en") {
                    "en".to_string()
                } else {
                    l.chars().take(2).collect()
                }
            })
            .unwrap_or_default();
        let ep_label = st
            .play_episode
            .as_ref()
            .map(|e| format!("S{} E{}", e.season, e.number))
            .unwrap_or_default();
        // auto-resume: posisi episode yang sama persis, bukan episode lain
        let start_secs = if st.store.prefs.remember_position {
            st.play_item
                .as_ref()
                .and_then(|item| {
                    st.store
                        .history
                        .iter()
                        .find(|h| h.item.fav_key() == item.fav_key() && h.episode_label == ep_label)
                        .map(|h| h.position_secs)
                })
                .filter(|p| *p > 10)
                .unwrap_or(0)
        } else {
            0
        };
        match launch_player(&url, sub_url.as_deref(), &subtitle_lang, &title, &info.kind, start_secs, external, st.tx.clone()) {
            Ok(msg) => {
                ui.set_player_status(
                    if start_secs > 10 {
                        format!("{msg} Melanjutkan dari {}:{:02}.", start_secs / 60, start_secs % 60)
                    } else {
                        msg
                    }
                    .into(),
                );
                if let Some(item) = st.play_item.clone() {
                    // jangan timpa posisi resume dengan 1 detik
                    st.store.push_history(item, ep_label, start_secs.max(1), info.duration_secs);
                }
            }
            Err(e) => ui.set_player_status(e.into()),
        }
        }
    });
    {
        let h = play_handler.clone();
        ui.on_play_external(move || h(false));
    }
    ui.on_play_fallback(move || play_handler(true));

    // ---- polling event dari thread pekerja ----
    let timer = Timer::default();
    let weak = ui.as_weak();
    let st = state.clone();
    let rx_poll = rx.clone();
    timer.start(TimerMode::Repeated, Duration::from_millis(150), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut events: Vec<Event> = {
            let rx = rx_poll.lock().unwrap();
            let mut v = Vec::new();
            while let Ok(e) = rx.try_recv() {
                v.push(e);
            }
            v
        };
        #[cfg(target_os = "android")]
        events.extend(crate::android_player::drain_events());
        if events.is_empty() {
            // refresh poster tertunda (coalescing) tetap dijalankan
            let mut st = st.borrow_mut();
            if st.poster_dirty
                && st.last_poster_refresh.map(|t| t.elapsed() >= Duration::from_millis(300)).unwrap_or(true)
            {
                st.poster_dirty = false;
                st.last_poster_refresh = Some(std::time::Instant::now());
                refresh_poster_page(&ui, &mut st);
            }
            return;
        }
        let mut st = st.borrow_mut();
        let mut poster_arrived = false;
        for event in events {
            match event {
                Event::Catalog(provider, result) => {
                    if std::env::var("ANDFLIX_DEBUG_POSTER").is_ok() {
                        eprintln!("[catalog] {:?} ok={}", provider, result.is_ok());
                    }
                    ui.set_loading(false);
                    match result {
                        Ok(cat) => {
                            st.catalogs.insert(provider, cat);
                            if provider == st.provider && ui.get_page() == 0 {
                                refresh_home(&ui, &mut st);
                            }
                        }
                        Err(e) => ui.set_error(format!("Katalog {} gagal dimuat: {}", provider.label(), e.message).into()),
                    }
                }
                Event::Search(provider, query, result) => {
                    ui.set_loading(false);
                    match result {
                        Ok(items) => {
                            ui.set_search_info(
                                format!("{} hasil untuk “{}” · {}", items.len(), query, provider.label()).into(),
                            );
                            st.search_items = items;
                            let cards: Vec<CardData> = st.search_items.clone().iter().map(|i| st.card(i)).collect();
                            ui.set_search_results(ModelRc::new(VecModel::from(cards)));
                        }
                        Err(e) => ui.set_search_info(format!("Pencarian gagal: {}", e.message).into()),
                    }
                }
                Event::Popular(_provider, result) => {
                    ui.set_loading(false);
                    match result {
                        Ok(items) => {
                            st.popular_items = items.iter().take(10).cloned().collect();
                            let cards: Vec<CardData> = st.popular_items.clone().iter().map(|i| st.card(i)).collect();
                            ui.set_popular(ModelRc::new(VecModel::from(cards)));
                        }
                        Err(e) => ui.set_status(format!("Populer gagal dimuat: {}", e.message).into()),
                    }
                }
                Event::Detail(result) => {
                    ui.set_loading(false);
                    match result {
                        Ok(detail) => {
                            let detail = *detail;
                            ui.set_detail_title(detail.item.title.clone().into());
                            ui.set_detail_provider(detail.item.provider.label().into());
                            ui.set_detail_tag(detail.item.type_label.clone().into());
                            ui.set_detail_rating(
                                if detail.item.rating > 0.0 { format!("{:.1}", detail.item.rating).into() } else { "".into() },
                            );
                            ui.set_detail_meta(
                                format!("{} · {}", detail.item.year, detail.item.genres.join(", ")).into(),
                            );
                            ui.set_detail_desc(detail.item.description.clone().into());
                            ui.set_detail_is_fav(st.store.is_favorite(&detail.item));
                            let img = st.backdrop_image(&detail.item);
                            ui.set_detail_backdrop(img);
                            let eps: Vec<EpisodeData> = detail
                                .episodes
                                .iter()
                                .map(|e| EpisodeData {
                                    label: if detail.item.category == 1 {
                                        format!("S{} · E{}", e.season, e.number).into()
                                    } else {
                                        "FILM".into()
                                    },
                                    title: if e.title.is_empty() {
                                        format!("Episode {}", e.number).into()
                                    } else {
                                        e.title.clone().into()
                                    },
                                    meta: if e.duration_secs > 0 {
                                        format!("{} mnt", e.duration_secs / 60).into()
                                    } else {
                                        "".into()
                                    },
                                })
                                .collect();
                            ui.set_detail_episodes(ModelRc::new(VecModel::from(eps)));
                            let facts: Vec<FactData> = detail
                                .facts
                                .iter()
                                .map(|(k, v)| FactData { k: k.clone().into(), v: v.clone().into() })
                                .collect();
                            ui.set_detail_facts(ModelRc::new(VecModel::from(facts)));
                            let recs: Vec<CardData> = detail.recommendations.clone().iter().map(|i| st.card(i)).collect();
                            ui.set_detail_recs(ModelRc::new(VecModel::from(recs)));
                            let cast: Vec<CastData> = detail
                                .cast
                                .iter()
                                .map(|c| CastData {
                                    name: c.name.clone().into(),
                                    role: c.role.clone().into(),
                                    image: st.poster_image(&c.image, 160),
                                })
                                .collect();
                            ui.set_detail_cast(ModelRc::new(VecModel::from(cast)));
                            st.detail = Some(detail);
                        }
                        Err(e) => ui.set_status(format!("Detail gagal dimuat: {}", e.message).into()),
                    }
                }
                Event::PlayReady(result) => {
                    ui.set_loading(false);
                    match result {
                        Ok(info) => {
                            let info = *info;
                            let mut subs: Vec<SharedString> = vec!["Mati".into()];
                            for s in &info.subtitles {
                                subs.push(format!("{} ({})", s.label, s.lang).into());
                            }
                            // pilih subtitle default sesuai preferensi
                            let pref = st.store.prefs.subtitle_lang.clone();
                            let mut chosen = 0;
                            if pref != "off" {
                                if let Some(pos) = info
                                    .subtitles
                                    .iter()
                                    .position(|s| s.lang.to_lowercase().starts_with(&pref[..2.min(pref.len())]))
                                {
                                    chosen = pos as i32 + 1;
                                } else if !info.subtitles.is_empty() {
                                    chosen = 1;
                                }
                            }
                            ui.set_player_subtitles(ModelRc::new(VecModel::from(subs)));
                            ui.set_player_subtitle_index(chosen);
                            ui.set_player_preview(info.preview_secs > 0);
                            let mut info_text = format!(
                                "Stream asli siap{}",
                                if info.duration_secs > 0 {
                                    format!(" · durasi {} mnt", info.duration_secs / 60)
                                } else {
                                    String::new()
                                }
                            );
                            if !info.codec.is_empty() {
                                info_text.push_str(&format!(" · codec {}", info.codec));
                            }
                            if info.preview_secs > 0 {
                                info_text.push_str(&format!(" · preview {} dtk dari sumber", info.preview_secs));
                            }
                            ui.set_player_info(info_text.into());
                            ui.set_player_status("Tekan Putar Sekarang untuk membuka player native.".into());
                            st.play_info = Some(info);
                        }
                        Err(e) => {
                            if e.needs_login() {
                                ui.set_player_status(
                                    "Playback LokLok wajib login. Buka Pengaturan → Akun LokLok, login, lalu coba lagi.".into(),
                                );
                            } else {
                                ui.set_player_status(format!("Stream gagal disiapkan: {}", e.message).into());
                            }
                        }
                    }
                }
                Event::Login(result) => {
                    st.login_in_flight = false;
                    ui.set_login_loading(false);
                    match result {
                        Ok(email) => {
                            st.store.loklok_token = st.lok.token();
                            st.store.loklok_email_masked = Some(mask_email(&email));
                            st.store.save();
                            ui.set_login_password("".into());
                            ui.set_login_status("Login berhasil. Playback LokLok aktif.".into());
                            refresh_account(&ui, &st);
                            // katalog LokLok dimuat ulang dengan sesi
                            st.catalogs.remove(&Provider::LokLok);
                        }
                        Err(e) => ui.set_login_status(format!("Login gagal: {}", e.message).into()),
                    }
                }
                Event::Poster(key, result) => {
                    if std::env::var("ANDFLIX_DEBUG_POSTER").is_ok() {
                        eprintln!("[poster] ok={} pending={}", result.is_some(), st.poster_pending.len());
                    }
                    st.poster_pending.remove(&key);
                    if result.is_none() {
                        st.poster_failed.insert(key.clone(), std::time::Instant::now());
                    }
                    if let Some((w, h, bytes)) = result {
                        let buffer = SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&bytes, w, h);
                        if st.posters.len() > 180 {
                            let drop_keys: Vec<String> = st.posters.keys().take(60).cloned().collect();
                            for k in drop_keys {
                                st.posters.remove(&k);
                            }
                        }
                        st.posters.insert(key, Image::from_rgba8(buffer));
                        poster_arrived = true;
                    }
                }
                Event::SourceStatus(text) => ui.set_source_status(text.into()),
                Event::PlayerEvent(event, pos_ms, dur_ms, message) => {
                    // 1 posisi, 2 selesai, 3 error, 4 ditutup (MainActivity.java)
                    if let Some(item) = st.play_item.clone() {
                        let ep_label = st
                            .play_episode
                            .as_ref()
                            .map(|e| format!("S{} E{}", e.season, e.number))
                            .unwrap_or_default();
                        let dur = if dur_ms > 0 { dur_ms / 1000 } else { st.play_info.as_ref().map(|i| i.duration_secs).unwrap_or(0) };
                        if pos_ms > 0 {
                            st.store.push_history(item, ep_label, pos_ms / 1000, dur);
                        }
                    }
                    match event {
                        2 => ui.set_player_status("Selesai diputar.".into()),
                        3 => ui.set_player_status(
                            format!("Player error: {message}. Coba tombol Pemutar Eksternal.").into(),
                        ),
                        4 => ui.set_player_status("Player ditutup. Posisi tersimpan untuk Lanjutkan Menonton.".into()),
                        _ => {}
                    }
                }
            }
        }
        if poster_arrived {
            let due = st.last_poster_refresh.map(|t| t.elapsed() >= Duration::from_millis(300)).unwrap_or(true);
            if !due {
                st.poster_dirty = true;
            } else {
                st.poster_dirty = false;
                st.last_poster_refresh = Some(std::time::Instant::now());
                refresh_poster_page(&ui, &mut st);
            }
        }
    });

    // rotasi hero
    let hero_timer = Timer::default();
    let weak = ui.as_weak();
    let st = state.clone();
    hero_timer.start(TimerMode::Repeated, Duration::from_secs(7), move || {
        let Some(ui) = weak.upgrade() else { return };
        if ui.get_page() != 0 {
            return;
        }
        let mut st = st.borrow_mut();
        if let Some(cat) = st.catalogs.get(&st.provider) {
            if cat.hero.len() > 1 {
                st.hero_index = (st.hero_index + 1) % cat.hero.len();
                refresh_home(&ui, &mut st);
            }
        }
    });

    ui.run().expect("jalankan UI");
    drop(timer);
    drop(hero_timer);
}

use slint::TimerMode;

#[cfg(target_os = "android")]
mod android_player {
    use std::sync::{mpsc, Mutex, OnceLock};

    pub fn open_external(url: &str, title: &str) -> Result<String, String> {
        crate::android_intent::open_video(url, title)
    }

    pub fn play_embedded(
        url: &str,
        mime: &str,
        subtitle_url: Option<&str>,
        subtitle_lang: &str,
        title: &str,
        start_ms: i64,
    ) -> Result<String, String> {
        crate::android_intent::play_embedded(url, mime, subtitle_url, subtitle_lang, title, start_ms)
    }

    fn channel() -> &'static (mpsc::Sender<crate::Event>, Mutex<mpsc::Receiver<crate::Event>>) {
        static CH: OnceLock<(mpsc::Sender<crate::Event>, Mutex<mpsc::Receiver<crate::Event>>)> = OnceLock::new();
        CH.get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            (tx, Mutex::new(rx))
        })
    }

    pub fn drain_events() -> Vec<crate::Event> {
        let rx = channel().1.lock().unwrap();
        let mut v = Vec::new();
        while let Ok(e) = rx.try_recv() {
            v.push(e);
        }
        v
    }

    /// Callback dari MainActivity.java (Media3) — nama simbol JNI persis.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_id_andflix_app_MainActivity_nativeOnPlayerEvent(
        mut env: jni::JNIEnv,
        _this: jni::objects::JObject,
        event: jni::sys::jint,
        position_ms: jni::sys::jlong,
        duration_ms: jni::sys::jlong,
        message: jni::objects::JString,
    ) {
        let msg: String = env
            .get_string(&message)
            .map(|s| s.into())
            .unwrap_or_default();
        let _ = channel().0.send(crate::Event::PlayerEvent(
            event,
            position_ms,
            duration_ms,
            msg,
        ));
    }
}

#[cfg(target_os = "android")]
mod android_intent {
    use std::sync::OnceLock;
    pub static APP: OnceLock<slint::android::AndroidApp> = OnceLock::new();

    /// Putar embedded Media3/ExoPlayer di MainActivity (overlay PlayerView).
    pub fn play_embedded(
        url: &str,
        mime: &str,
        subtitle_url: Option<&str>,
        subtitle_lang: &str,
        title: &str,
        start_ms: i64,
    ) -> Result<String, String> {
        let app = APP.get().ok_or("AndroidApp belum siap")?;
        unsafe {
            let vm_ptr = app.vm_as_ptr() as *mut jni::sys::JavaVM;
            let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
            let vm = jni::JavaVM::from_raw(vm_ptr).map_err(|e| format!("JavaVM: {e}"))?;
            let mut env = vm.attach_current_thread().map_err(|e| format!("attach JNI: {e}"))?;
            let activity = jni::objects::JObject::from_raw(activity_ptr);
            let url_j = env.new_string(url).map_err(|e| e.to_string())?;
            let mime_j = env.new_string(mime).map_err(|e| e.to_string())?;
            let sub_j = env.new_string(subtitle_url.unwrap_or("")).map_err(|e| e.to_string())?;
            let lang_j = env.new_string(subtitle_lang).map_err(|e| e.to_string())?;
            let title_j = env.new_string(title).map_err(|e| e.to_string())?;
            env.call_method(
                &activity,
                "playVideo",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J)V",
                &[
                    (&url_j).into(),
                    (&mime_j).into(),
                    (&sub_j).into(),
                    (&lang_j).into(),
                    (&title_j).into(),
                    jni::objects::JValue::Long(start_ms),
                ],
            )
            .map_err(|e| format!("Player embedded gagal dimulai: {e}"))?;
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
                return Err("Player embedded error di Android. Coba Pemutar Eksternal.".into());
            }
        }
        Ok("Memutar di dalam aplikasi (Media3/ExoPlayer).".into())
    }

    /// Buka pemutar eksternal Android lewat Intent ACTION_VIEW (JNI).
    pub fn open_video(url: &str, title: &str) -> Result<String, String> {
        let app = APP.get().ok_or("AndroidApp belum siap")?;
        // SAFETY: pointer aktivitas dari android-activity, dipakai sesaat untuk JNI.
        unsafe {
            let vm_ptr = app.vm_as_ptr() as *mut jni::sys::JavaVM;
            let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
            let vm = jni::JavaVM::from_raw(vm_ptr).map_err(|e| format!("JavaVM: {e}"))?;
            let mut env = vm.attach_current_thread().map_err(|e| format!("attach JNI: {e}"))?;
            let activity = jni::objects::JObject::from_raw(activity_ptr);

            let intent_class = env.find_class("android/content/Intent").map_err(|e| e.to_string())?;
            let action = env.new_string("android.intent.action.VIEW").map_err(|e| e.to_string())?;
            let intent = env
                .new_object(&intent_class, "(Ljava/lang/String;)V", &[(&action).into()])
                .map_err(|e| e.to_string())?;
            let uri_class = env.find_class("android/net/Uri").map_err(|e| e.to_string())?;
            let url_j = env.new_string(url).map_err(|e| e.to_string())?;
            let uri = env
                .call_static_method(&uri_class, "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[(&url_j).into()])
                .map_err(|e| e.to_string())?
                .l()
                .map_err(|e| e.to_string())?;
            let mime = env.new_string("video/*").map_err(|e| e.to_string())?;
            env.call_method(
                &intent,
                "setDataAndType",
                "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
                &[(&uri).into(), (&mime).into()],
            )
            .map_err(|e| e.to_string())?;
            let title_key = env.new_string("title").map_err(|e| e.to_string())?;
            let title_j = env.new_string(title).map_err(|e| e.to_string())?;
            let _ = env.call_method(
                &intent,
                "putExtra",
                "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
                &[(&title_key).into(), (&title_j).into()],
            );
            env.call_method(&activity, "startActivity", "(Landroid/content/Intent;)V", &[(&intent).into()])
                .map_err(|e| format!("Tidak ada pemutar video Android yang bisa membuka stream ini: {e}"))?;
        }
        Ok("Membuka pemutar video Android…".into())
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    // data dir aplikasi Android
    if let Some(path) = app.internal_data_path() {
        std::env::set_var("ANDFLIX_DATA_DIR", path.join("andflix"));
    }
    let _ = android_intent::APP.set(app.clone());
    slint::android::init(app).expect("init Slint Android");
    run();
}
