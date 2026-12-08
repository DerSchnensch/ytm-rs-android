//! Deezer playlists, from Deezer's open API (api.deezer.com): any public playlist, no
//! sign-in or key needed.

use anyhow::{Context, Result, bail};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde_json::Value;

use super::spotify::{Entry, Playlist, Source, Track};

const API: &str = "https://api.deezer.com";
/// Songs a page; Deezer serves up to this many at once.
const PAGE: usize = 100;

/// A Deezer link's path, split at its slashes: `/en/playlist/123`, `/playlist/123`.
pub fn parse(parts: &[&str]) -> Result<Source> {
    let at = parts.iter().position(|p| *p == "playlist").context(crate::tr!("transfer-error-not-playlist-link"))?;
    match parts.get(at + 1) {
        Some(id) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => Ok(Source::Deezer((*id).to_owned())),
        _ => bail!(crate::tr!("transfer-error-not-playlist-link")),
    }
}

fn http() -> Result<reqwest::Client> {
    Ok(crate::proxy::apply(reqwest::Client::builder())
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(20))
        .build()?)
}

/// One API call; Deezer answers a missing or private playlist with an `error` object.
async fn get(http: &reqwest::Client, url: &str) -> Result<Value> {
    let mut tries = 0;
    loop {
        tries += 1;
        let resp = http.get(url).header("Accept-Language", "en").send().await.and_then(|r| r.error_for_status());
        match resp {
            Ok(r) => {
                let body: Value = r.json().await?;
                if let Some(e) = body.get("error") {
                    // 4: too many requests a second.
                    if e["code"] == 4 && tries < 4 {
                        tokio::time::sleep(std::time::Duration::from_millis(800 * tries)).await;
                        continue;
                    }
                    log::warn!("deezer {url}: {e}");
                    bail!(crate::tr!("transfer-error-deezer-not-found"));
                }
                return Ok(body);
            }
            Err(e) if tries < 3 && e.status().is_none_or(|s| s.is_server_error()) => {
                tokio::time::sleep(std::time::Duration::from_millis(500 * tries)).await;
            }
            Err(e) => return Err(e).context("Deezer didn't answer"),
        }
    }
}

/// A playlist's name, owner, size and cover.
pub async fn info(id: &str) -> Result<Entry> {
    let p = get(&http()?, &format!("{API}/playlist/{id}")).await?;
    Ok(Entry {
        source: Source::Deezer(id.to_owned()),
        name: p["title"].as_str().unwrap_or_default().trim().to_owned(),
        owner: p["creator"]["name"].as_str().unwrap_or_default().to_owned(),
        count: p["nb_tracks"].as_u64().map(|n| n as usize),
        art: p["picture_small"].as_str().map(str::to_owned),
    })
}

/// The whole playlist: its details for the name and size, then every page at once.
pub async fn playlist(id: &str, on_progress: impl Fn(usize, usize)) -> Result<Playlist> {
    let http = http()?;
    let p = get(&http, &format!("{API}/playlist/{id}")).await?;
    let name = p["title"].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Deezer").to_owned();
    let total = p["nb_tracks"].as_u64().unwrap_or(0) as usize;
    on_progress(0, total);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let (http, done) = (&http, &done);
    let mut pages: Vec<(usize, Vec<Value>)> = stream::iter((0..total.max(1)).step_by(PAGE))
        .map(|index| async move {
            let page = get(http, &format!("{API}/playlist/{id}/tracks?index={index}&limit={PAGE}")).await?;
            let items = page["data"].as_array().cloned().unwrap_or_default();
            Ok::<_, anyhow::Error>((index, items))
        })
        .buffer_unordered(4)
        .inspect_ok(|(_, items)| on_progress(done.fetch_add(items.len(), std::sync::atomic::Ordering::Relaxed) + items.len(), total))
        .try_collect()
        .await?;
    pages.sort_by_key(|(index, _)| *index);
    let items: Vec<Value> = pages.into_iter().flat_map(|(_, items)| items).collect();
    to_playlist(name, &items)
}

fn to_playlist(name: String, items: &[Value]) -> Result<Playlist> {
    let mut tracks = Vec::with_capacity(items.len());
    let mut skipped = 0;
    for item in items {
        match parse_track(item) {
            Some(t) => tracks.push(t),
            None => skipped += 1,
        }
    }
    anyhow::ensure!(!tracks.is_empty(), crate::tr!("transfer-error-empty"));
    Ok(Playlist { name, tracks, skipped })
}

fn parse_track(item: &Value) -> Option<Track> {
    // Podcast episodes and the like aren't songs.
    if item["type"].as_str().is_some_and(|t| t != "track") {
        return None;
    }
    let name = item["title"].as_str()?.trim();
    let artist = item["artist"]["name"].as_str()?.trim();
    (!name.is_empty() && !artist.is_empty()).then(|| Track {
        name: name.to_owned(),
        artists: vec![artist.to_owned()],
        local: false,
        art: item["album"]["cover_small"].as_str().map(str::to_owned),
        duration: item["duration"].as_u64().map(|s| s as u32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks() {
        let item = serde_json::json!({"type": "track", "title": "Blinding Lights", "duration": 200, "artist": {"name": "The Weeknd"}, "album": {"cover_small": "https://e-cdns-images.dzcdn.net/x/56x56.jpg"}});
        let t = parse_track(&item).unwrap();
        assert_eq!((t.name.as_str(), t.artists[0].as_str(), t.duration), ("Blinding Lights", "The Weeknd", Some(200)));
        assert!(parse_track(&serde_json::json!({"type": "episode", "title": "x", "artist": {"name": "y"}})).is_none());
    }

    /// Live: reads a public playlist (`cargo test -- --ignored deezer_live --nocapture`).
    #[tokio::test]
    #[ignore]
    async fn deezer_live() {
        // Deezer's own "Top Worldwide" chart playlist.
        let e = info("3155776842").await.unwrap();
        println!("{} by {} · {:?} songs", e.name, e.owner, e.count);
        let p = playlist("3155776842", |_, _| {}).await.unwrap();
        println!("{} songs, first {} by {:?}", p.tracks.len(), p.tracks[0].name, p.tracks[0].artists);
        assert!(p.tracks.len() > 20);
        assert_eq!(Some(p.tracks.len() + p.skipped), e.count);
    }
}
