//! Explicit, one-shot snapshot of visible music links. No account APIs or secrets.
use std::collections::HashSet;
use url::Url;

pub const CAPTURE: &str = include_str!("library_snapshot.js");
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub path: String,
    pub kind: &'static str,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub library: Vec<Entry>,
    pub page: Vec<Entry>,
}

fn clean_title(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect()
}
fn music_path(path: &str) -> Option<(String, &'static str)> {
    if path == "/collection/tracks" { return Some((path.into(), "Liked songs")); }
    let mut seg = path.strip_prefix('/')?.split('/');
    let kind = match seg.next()? {
        "playlist" => "Playlist", "album" => "Album", "artist" => "Artist",
        "track" => "Track", "show" => "Show", "episode" => "Episode", _ => return None,
    };
    let id = seg.next()?;
    if seg.next().is_some() || id.len() != 22 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) { return None; }
    Some((path.into(), kind))
}
fn read_entries(value: &serde_json::Value) -> Vec<Entry> {
    let mut seen = HashSet::new();
    value.as_array().into_iter().flatten().take(160).filter_map(|v| {
        let (path, kind) = music_path(v.get("path")?.as_str()?)?;
        let title = clean_title(v.get("title")?.as_str()?);
        if title.is_empty() || !seen.insert(path.clone()) { return None; }
        Some(Entry { title, path, kind })
    }).collect()
}
pub fn decode(raw: &str) -> Result<Snapshot, String> {
    if raw.len() > 256 * 1024 { return Err("Snapshot exceeded size limit.".into()); }
    let outer: serde_json::Value = serde_json::from_str(raw).map_err(|_| "Could not decode the page snapshot.".to_string())?;
    // Wry serializes callback results as JSON. Accept a nested JSON string too.
    let value = if let Some(s) = outer.as_str() {
        serde_json::from_str(s).map_err(|_| "Could not decode the page snapshot.".to_string())?
    } else { outer };
    if value.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err("Open the signed-in Spotify music page and try again.".into());
    }
    Ok(Snapshot { library: read_entries(&value["library"]), page: read_entries(&value["page"]) })
}
pub fn item_url(path: &str) -> Option<String> {
    let (path, _) = music_path(path)?;
    Some(format!("https://open.spotify.com{path}"))
}
pub fn playable_path(path: &str) -> bool {
    music_path(path).is_some_and(|(_, kind)| matches!(kind, "Playlist" | "Album" | "Track" | "Liked songs"))
}
pub fn play_script(path: &str) -> Option<String> {
    if !playable_path(path) { return None; }
    Some(include_str!("play_request.js").replace("__TARGET_PATH__", &serde_json::to_string(path).ok()?))
}
pub fn play_result(raw: &str) -> Result<String, String> {
    let value = serde_json::from_str::<String>(raw).unwrap_or_else(|_| raw.to_owned());
    let s = value.as_str();
    if matches!(s, "waiting" | "clicked" | "already-playing") { Ok(s.into()) }
    else { Err("Unrecognized player response".into()) }
}
pub fn search_url(query: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() { return None; }
    let mut url = Url::parse("https://open.spotify.com/search/").ok()?;
    url.path_segments_mut().ok()?.pop_if_empty().push(query);
    Some(url.to_string())
}
pub fn matches(entry: &Entry, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || entry.title.to_lowercase().contains(&query) || entry.kind.to_lowercase().contains(&query)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn rejects_external_or_invalid_paths() {
        for p in ["https://evil.test/", "//evil.test/", "/playlist/abc", "/collection/tracks?token=x", "/track/1234567890123456789012/other"] { assert!(item_url(p).is_none()); }
        assert!(item_url("/collection/tracks").is_some());
    }
    #[test] fn snapshot_validates_and_deduplicates() {
        let raw = r#"{"ok":true,"library":[{"title":" A  B ","path":"/playlist/1234567890123456789012"},{"title":"Dup","path":"/playlist/1234567890123456789012"},{"title":"Bad","path":"/account"}],"page":[]}"#;
        let s = decode(raw).unwrap(); assert_eq!(s.library.len(), 1); assert_eq!(s.library[0].title, "A B");
        assert_eq!(s, decode(&serde_json::to_string(raw).unwrap()).unwrap());
        assert!(matches(&s.library[0], "a b"));
    }
    #[test] fn play_targets_are_restricted() {
        assert!(play_script("/collection/tracks").is_some());
        assert!(play_script("/playlist/1234567890123456789012").is_some());
        assert!(play_script("/artist/1234567890123456789012").is_none());
        assert!(play_script("/playlist/invalid").is_none());
        assert_eq!(play_result(r#""clicked""#).unwrap(), "clicked");
        assert!(play_result("null").is_err());
    }
    #[test] fn search_is_encoded_as_path_segment() {
        let u = Url::parse(&search_url("LANY / XXL?#").unwrap()).unwrap();
        assert_eq!(u.host_str(), Some("open.spotify.com")); assert!(u.query().is_none()); assert!(u.fragment().is_none());
        assert!(u.path().starts_with("/search/"));
    }
}
