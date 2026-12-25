//! Optional local browser bookmark. Never used as an identity, login,
//! character source or network destination by the assistant.
use crate::{item, storage};
use anyhow::{Context, Result, ensure};
use caseless::default_case_fold_str as fold;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use rusqlite::Connection;

const PREFIX: &str = "https://poe.ninja/poe2/";
const INVALID: &str = "Use a complete PoE2 character page without credentials, query or fragment";
pub fn validate(league: &str, name: &str, url: &str) -> Result<String> {
    ensure!(url.len() <= 2048, "{INVALID}");
    let relative = url.strip_prefix(PREFIX).context(INVALID)?;
    let fields = relative
        .strip_suffix('/')
        .unwrap_or(relative)
        .split('/')
        .map(|s| {
            let text = percent_decode_str(s).decode_utf8().context(INVALID)?;
            ensure!(
                !text.is_empty()
                    && text.trim() == text
                    && !matches!(&*text, "." | "..")
                    && !text.contains(['/', '\\', '%', '#', '?', '@', ':', '='])
                    && !text.chars().any(|c| c.is_control()),
                "{INVALID}"
            );
            Ok(text.into_owned())
        })
        .collect::<Result<Vec<_>>>()?;
    let slug = match fields.as_slice() {
        [profile, _, slug, character, _] if profile == "profile" && character == "character" => {
            slug
        }
        [builds, slug, character, _, _] if builds == "builds" && character == "character" => slug,
        _ => anyhow::bail!(INVALID),
    };
    let league = fold(league);
    let joined = league
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>();
    ensure!(
        fold(&fields[4]) == fold(name) && [league, joined].contains(&fold(slug)),
        "The page must match the selected character and league"
    );
    const ENCODE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    let url = format!(
        "{PREFIX}{}",
        fields
            .iter()
            .map(|s| utf8_percent_encode(s, ENCODE).to_string())
            .collect::<Vec<_>>()
            .join("/")
    );
    ensure!(url.len() <= 2048, "{INVALID}");
    Ok(url)
}
fn key(league: &str, name: &str) -> String {
    format!(
        "character-page/{}",
        item::hash(&serde_json::json!([league, fold(name)]).to_string())
    )
}
pub fn set(db: &Connection, league: &str, name: &str, page: Option<&str>) -> Result<()> {
    let saved = super::require(db, league, name)?;
    let key = key(&saved.league, &saved.name);
    if let Some(raw) = page {
        storage::save(db, &key, &validate(league, name, raw)?)?;
    } else {
        db.execute("DELETE FROM preferences WHERE name=?", [key])?;
    }
    Ok(())
}
pub fn get(db: &Connection, league: &str, name: &str) -> Result<Option<String>> {
    storage::load::<String>(db, &key(league, name))?
        .map(|v| validate(league, name, &v))
        .transpose()
}
