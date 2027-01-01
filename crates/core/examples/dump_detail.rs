//! Dump bentuk respons detail/like LokLok (kunci + contoh ringkas) untuk audit parser.
use andflix_core::{loklok::LokLokClient, Store};
use serde_json::Value;

fn shape(v: &Value, depth: usize) -> String {
    match v {
        Value::Object(o) => {
            let keys: Vec<String> = o
                .iter()
                .map(|(k, val)| {
                    let t = match val {
                        Value::Array(a) => format!("arr[{}]", a.len()),
                        Value::Object(_) => "obj".into(),
                        Value::String(s) => format!("str({})", s.chars().take(40).collect::<String>()),
                        Value::Number(n) => format!("num({n})"),
                        Value::Bool(b) => format!("bool({b})"),
                        Value::Null => "null".into(),
                    };
                    format!("{k}:{t}")
                })
                .collect();
            let mut out = keys.join(", ");
            if depth == 0 {
                for (k, val) in o {
                    if let Value::Array(a) = val {
                        if let Some(first) = a.first() {
                            out.push_str(&format!("\n  {k}[0] = {}", shape(first, 1)));
                        }
                    } else if val.is_object() {
                        out.push_str(&format!("\n  {k} = {}", shape(val, 1)));
                    }
                }
            }
            out
        }
        Value::Array(a) => format!("arr[{}] first={}", a.len(), a.first().map(|x| shape(x, depth + 1)).unwrap_or_default()),
        other => format!("{other}"),
    }
}

fn main() {
    let store = Store::load();
    let lok = LokLokClient::new(store.device_id.clone(), None);
    let cat = lok.catalog().expect("katalog");
    let mut tried = 0;
    for item in cat.hero.iter().chain(cat.sections.iter().flat_map(|s| s.items.iter())) {
        if tried >= 4 {
            break;
        }
        tried += 1;
        println!("\n=== {} id={} cat={}", item.title, item.id, item.category);
        match lok.detail_raw(&item.id, item.category) {
            Ok(d) => println!("detail keys: {}", shape(&d, 0)),
            Err(e) => println!("detail ERR {e}"),
        }
        match lok.like(&item.id, item.category, 20) {
            Ok(l) => println!("like shape: {}", shape(&l, 0)),
            Err(e) => println!("like ERR code={:?} {e}", e.code),
        }
        match lok.detail(&item.id, item.category) {
            Ok(d) => println!("parsed: cast={} rec={} rec_titles={:?}", d.cast.len(), d.recommendations.len(), d.recommendations.iter().take(3).map(|r| r.title.as_str()).collect::<Vec<_>>()),
            Err(e) => println!("parsed ERR {e}"),
        }
    }
}
