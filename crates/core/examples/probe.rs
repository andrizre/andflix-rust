//! Probe live tamu: katalog/search/detail/play kedua provider.
use andflix_core::{loklok::LokLokClient, moviebox, Store};

fn main() {
    let store = Store::load();
    println!("device_id len={}", store.device_id.len());

    println!("== MovieBox katalog");
    match moviebox::catalog() {
        Ok(cat) => {
            println!("hero={} sections={}", cat.hero.len(), cat.sections.len());
            for s in cat.sections.iter().take(5) {
                println!("  [{}] {} item, contoh: {}", s.title, s.items.len(), s.items.first().map(|i| i.title.as_str()).unwrap_or("-"));
            }
            if let Some(first) = cat.hero.first().or_else(|| cat.sections.first().and_then(|s| s.items.first())) {
                println!("== MovieBox detail {} ({})", first.title, first.id);
                match moviebox::detail(&first.id) {
                    Ok(d) => println!("detail ok: {} ep={} rec={}", d.item.title, d.episodes.len(), d.recommendations.len()),
                    Err(e) => println!("detail ERR: {e}"),
                }
            }
        }
        Err(e) => println!("katalog ERR: {e}"),
    }
    println!("== MovieBox search Avatar");
    match moviebox::search("Avatar") {
        Ok(items) => {
            println!("hasil={}", items.len());
            if let Some(it) = items.first() {
                println!("  pertama: {} ({}) cat={}", it.title, it.year, it.category);
                println!("== MovieBox stream {}", it.title);
                let (se, ep) = if it.category == 1 { (1, 1) } else { (0, 0) };
                match moviebox::play(&it.id, se, ep) {
                    Ok(p) => println!(
                        "stream ok: kind={:?} durasi={}s codec={} subs={} url_host={}",
                        p.kind,
                        p.duration_secs,
                        p.codec,
                        p.subtitles.len(),
                        p.url.split('/').nth(2).unwrap_or("-")
                    ),
                    Err(e) => println!("stream ERR: {e}"),
                }
            }
        }
        Err(e) => println!("search ERR: {e}"),
    }

    let lok = LokLokClient::new(store.device_id.clone(), None);
    println!("== LokLok katalog tamu");
    match lok.catalog() {
        Ok(cat) => {
            println!("hero={} sections={} tabs={}", cat.hero.len(), cat.sections.len(), cat.tabs.len());
            for s in cat.sections.iter().take(5) {
                println!("  [{}] {} item, contoh: {}", s.title, s.items.len(), s.items.first().map(|i| i.title.as_str()).unwrap_or("-"));
            }
            if let Some(first) = cat.hero.first().or_else(|| cat.sections.first().and_then(|s| s.items.first())) {
                println!("== LokLok detail {} id={} cat={}", first.title, first.id, first.category);
                match lok.detail(&first.id, first.category) {
                    Ok(d) => {
                        println!("detail ok: {} ep={} cast={} rec={}", d.item.title, d.episodes.len(), d.cast.len(), d.recommendations.len());
                        if let Some(ep) = d.episodes.first() {
                            println!("  ep1 id={} defs={:?}", ep.id, ep.definitions);
                            println!("== LokLok play tamu (harus A0230)");
                            match lok.play(&first.id, first.category, &ep.id, "GROOT_HD") {
                                Ok(p) => println!("play tamu TIDAK terduga ok: {}", p.url),
                                Err(e) => println!("play tamu ditolak: code={:?} msg={}", e.code, e.message),
                            }
                        }
                    }
                    Err(e) => println!("detail ERR: {e}"),
                }
            }
        }
        Err(e) => println!("katalog ERR: code={:?} {e}", e.code),
    }
    println!("== LokLok search avatar");
    match lok.search("avatar") {
        Ok(items) => println!("hasil={} contoh={}", items.len(), items.first().map(|i| i.title.as_str()).unwrap_or("-")),
        Err(e) => println!("search ERR: code={:?} {e}", e.code),
    }
    println!("== LokLok login dummy (harus ditolak upstream)");
    match lok.login("probe-tidak-ada@example.invalid", "salah") {
        Ok(_) => println!("login dummy TIDAK terduga ok"),
        Err(e) => println!("login ditolak: code={:?} msg={}", e.code, e.message),
    }
}
