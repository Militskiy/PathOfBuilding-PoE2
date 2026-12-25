//! PoB Buy Similar share format. No equipment search calls or seller interaction.
pub mod filters;
pub mod links;
use crate::item::hash;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::{
    fmt,
    io::{Read, Write},
};
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
pub const BUYOUT: &str = "securable";
pub fn segment(s: &str) -> String {
    utf8_percent_encode(s, SEGMENT).to_string()
}
pub fn league(name: &str) -> Result<&str> {
    ensure!(
        !name.trim().is_empty()
            && name == name.trim()
            && name.chars().count() <= 96
            && !name
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#'))
            && !matches!(name, "." | ".."),
        "Select a valid league before checking drops"
    );
    Ok(name)
}
fn shape(query: &Value) -> Result<()> {
    ensure!(
        query.is_object() && query.get("query").is_none(),
        "Expected a single search"
    );
    if let Some(list) = query.get("stats") {
        ensure!(
            list.as_array().is_some_and(|s| s
                .iter()
                .all(|g| g.is_object() && g.get("filters").is_none_or(Value::is_array))),
            "Invalid search groups"
        );
    }
    if let Some(groups) = query.get("filters") {
        ensure!(
            groups.as_object().is_some_and(|s| s
                .values()
                .all(|g| g.is_object() && g.get("filters").is_none_or(Value::is_object))),
            "Invalid search filters"
        );
    }
    Ok(())
}
pub fn encode(name: &str, mut query: Value) -> Result<String> {
    shape(&query)?;
    query["status"] = json!({"option":BUYOUT});
    let raw = serde_json::to_vec(&query)?;
    ensure!(raw.len() <= 16384, "Search too large");
    let mut enc = GzEncoder::new(vec![], Compression::new(6));
    enc.write_all(&raw)?;
    let token = URL_SAFE_NO_PAD.encode(enc.finish()?);
    ensure!(token.len() <= 16000, "Share too large");
    Ok(format!(
        "https://pathofexile2.com/trade/search/poe2/{}/{token}",
        segment(league(name)?)
    ))
}

// Reject duplicate object fields at any depth. Different JSON readers can otherwise
// disagree about the active status, league filters or price constraints.
struct Strict(Value);
impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Strict;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("unambiguous JSON")
            }
            fn visit_bool<E: de::Error>(self, x: bool) -> std::result::Result<Strict, E> {
                Ok(Strict(x.into()))
            }
            fn visit_i64<E: de::Error>(self, x: i64) -> std::result::Result<Strict, E> {
                Ok(Strict(x.into()))
            }
            fn visit_u64<E: de::Error>(self, x: u64) -> std::result::Result<Strict, E> {
                Ok(Strict(x.into()))
            }
            fn visit_f64<E: de::Error>(self, x: f64) -> std::result::Result<Strict, E> {
                serde_json::Number::from_f64(x)
                    .map(|v| Strict(v.into()))
                    .ok_or_else(|| E::custom("Invalid number"))
            }
            fn visit_str<E: de::Error>(self, x: &str) -> std::result::Result<Strict, E> {
                Ok(Strict(x.into()))
            }
            fn visit_unit<E: de::Error>(self) -> std::result::Result<Strict, E> {
                Ok(Strict(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Strict, A::Error> {
                let mut values = vec![];
                while let Some(Strict(value)) = seq.next_element()? {
                    values.push(value)
                }
                Ok(Strict(values.into()))
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Strict, A::Error> {
                let mut values = serde_json::Map::new();
                while let Some((key, Strict(value))) = map.next_entry::<String, Strict>()? {
                    if values.insert(key, value).is_some() {
                        return Err(de::Error::custom("Repeated search field"));
                    }
                }
                Ok(Strict(Value::Object(values)))
            }
        }
        d.deserialize_any(Object)
    }
}
pub fn strict_json(bytes: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice::<Strict>(bytes)?.0)
}
fn decode(url: &str, name: &str) -> Result<Value> {
    league(name)?;
    ensure!(
        url.len() <= 18000
            && url.starts_with("https://")
            && url
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b":./_%~=-".contains(&b)),
        "Use a clean official HTTPS search URL"
    );
    let rest = url.strip_prefix("https://").context("Expected HTTPS")?;
    let path = rest.strip_suffix('/').unwrap_or(rest);
    let mut parts = path.split('/');
    let site = parts.next().unwrap_or_default();
    let route = parts.next().unwrap_or_default();
    ensure!(
        matches!(
            (site, route),
            (
                "pathofexile2.com" | "www.pathofexile2.com",
                "trade" | "trade2"
            ) | ("pathofexile.com" | "www.pathofexile.com", "trade2")
        ),
        "Expected the official PoE2 trade site"
    );
    ensure!(
        parts.next() == Some("search") && parts.next() == Some("poe2"),
        "Expected a PoE2 search"
    );
    let encoded = parts.next().context("Missing league")?;
    ensure!(
        percent_decode_str(encoded).decode_utf8()? == name,
        "Wrong search league"
    );
    let token = parts.next().context("Missing share")?;
    ensure!(
        token.starts_with("H4sI")
            && token.len() <= 16000
            && parts.next().is_none()
            && !token.ends_with("==="),
        "An opaque search ID cannot verify Instant Buyout"
    );
    let bytes = URL_SAFE_NO_PAD.decode(token.trim_end_matches('='))?;
    let mut reader = GzDecoder::new(bytes.as_slice());
    let mut raw = Vec::new();
    reader.by_ref().take(16385).read_to_end(&mut raw)?;
    ensure!(
        raw.len() <= 16384 && reader.into_inner().is_empty(),
        "Invalid share size or trailing data"
    );
    let q = strict_json(&raw)?;
    shape(&q)?;
    Ok(q)
}
pub fn buyout(url: &str, name: &str) -> Result<Value> {
    let query = decode(url, name)?;
    ensure!(
        query["status"] == json!({"option":BUYOUT}),
        "Recheck this item under Instant Buyout"
    );
    Ok(query)
}
pub fn open(url: &str, name: &str) -> Result<()> {
    buyout(url, name)?;
    webbrowser::open(url).context("Could not open the official search")?;
    Ok(())
}
/// Old discovery searches can be reissued. Observations must use the original verified URL.
pub fn discovery(url: &str, name: &str) -> Result<String> {
    let mut query = decode(url, name)?;
    if let Some(groups) = query.get_mut("filters").and_then(Value::as_object_mut)
        && let Some(filters) = groups
            .get_mut("trade_filters")
            .and_then(|v| v.get_mut("filters"))
            .and_then(Value::as_object_mut)
    {
        filters.remove("price");
        if filters.is_empty() {
            groups.remove("trade_filters");
        }
    }
    if query
        .get("filters")
        .is_some_and(|v| v.as_object().is_some_and(|m| m.is_empty()))
    {
        query.as_object_mut().unwrap().remove("filters");
    }
    encode(name, query)
}
pub fn canonical(query: &mut Value) {
    match query {
        Value::Array(a) => a.iter_mut().for_each(canonical),
        Value::Object(o) => {
            if o.get("disabled") == Some(&Value::Bool(false)) {
                o.remove("disabled");
            }
            o.values_mut().for_each(canonical);
        }
        _ => {}
    }
}
pub fn search_key(url: &str, name: &str) -> Result<String> {
    let mut q = buyout(url, name)?;
    canonical(&mut q);
    if let Some(groups) = q.get_mut("stats").and_then(Value::as_array_mut) {
        for g in groups {
            if g["type"] == "and"
                && let Some(list) = g["filters"].as_array_mut()
            {
                list.sort_by_cached_key(Value::to_string)
            }
        }
    }
    Ok(hash(&json!([name, q]).to_string())[..24].to_owned())
}

// Legacy observation signatures used sorted, spaced, ASCII JSON. Reproduce the
// representation here so supplied observations remain addressable after migration.
pub fn legacy_json(value: &Value) -> String {
    match value {
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(legacy_json).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(o) => {
            let mut keys: Vec<_> = o.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.into_iter()
                    .map(|k| format!("{}: {}", legacy_json(&json!(k)), legacy_json(&o[k])))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        Value::String(_) => {
            let mut out = String::new();
            for c in value.to_string().chars() {
                if c.is_ascii() && c != '\x7f' {
                    out.push(c)
                } else {
                    for n in c.encode_utf16(&mut [0; 2]) {
                        out.push_str(&format!(r"\u{n:04x}"));
                    }
                }
            }
            out
        }
        _ => value.to_string(),
    }
}
fn tag(name: &str, query: &Value) -> String {
    hash(&legacy_json(&json!([name, query])))[..16].to_owned()
}
pub fn price_key(
    name: &str,
    signature: &Value,
    url: &str,
    broader: Option<&str>,
) -> Result<String> {
    let queries = std::iter::once(url)
        .chain(broader)
        .map(|link| buyout(link, name))
        .collect::<Result<Vec<_>>>()?;
    Ok(query_key(name, signature, queries))
}
fn query_key(name: &str, signature: &Value, queries: impl IntoIterator<Item = Value>) -> String {
    let mut key = format!(
        "{}-{}",
        &hash(name)[..12],
        &hash(&legacy_json(signature))[..16]
    );
    for mut q in queries {
        canonical(&mut q);
        key.push('-');
        key.push_str(&tag(name, &q));
    }
    key
}
pub fn scope(name: &str, key: &str, url: &str, broader: bool) -> Result<&'static str> {
    let tags: Vec<_> = key.split('-').collect();
    ensure!(
        (3..=4).contains(&tags.len())
            && tags[0] == &hash(name)[..12]
            && tags
                .iter()
                .skip(1)
                .all(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        "Wrong league or item key"
    );
    let expected = tags
        .get(2 + broader as usize)
        .context("No broader search")?;
    let mut query = buyout(url, name)?;
    canonical(&mut query);
    ensure!(
        query
            .pointer("/filters/trade_filters/filters/price")
            .is_none(),
        "A price ceiling cannot support a comparison"
    );
    let mut refined = false;
    loop {
        if tag(name, &query) == *expected {
            let rarity = query
                .pointer("/filters/type_filters/filters/rarity/option")
                .and_then(Value::as_str);
            if matches!(rarity, Some("rare" | "magic"))
                && query
                    .pointer("/stats/0/filters")
                    .and_then(Value::as_array)
                    .is_none_or(Vec::is_empty)
                && !refined
            {
                return Ok("base_only");
            }
            return Ok(if refined { "refined" } else { "matching" });
        }
        if query["stats"].as_array().is_none_or(|a| a.len() != 1) {
            break;
        }
        let Some(extra) = query["stats"][0]["filters"]
            .as_array_mut()
            .and_then(Vec::pop)
        else {
            break;
        };
        let Some(id) = extra["id"].as_str() else {
            break;
        };
        let valid = id.strip_prefix("pseudo.pseudo_").is_some_and(|v| {
            !v.is_empty()
                && v.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }) || id.split_once(".stat_").is_some_and(|(k, n)| {
            !k.is_empty()
                && !n.is_empty()
                && k.bytes().all(|b| b.is_ascii_lowercase())
                && n.bytes().all(|b| b.is_ascii_digit())
        });
        if !valid
            || extra.as_object().is_none_or(|m| m.len() != 2)
            || extra["value"].as_object().is_none_or(|m| {
                m.is_empty()
                    || m.iter()
                        .any(|(k, v)| !matches!(k.as_str(), "min" | "max") || !v.is_number())
            })
        {
            break;
        }
        refined = true;
    }
    bail!("Result filters do not match this price key and comparison scope")
}
