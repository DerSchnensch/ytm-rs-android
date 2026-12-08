//! Apple Music playlists, from their public share page (what a browser shows for a
//! music.apple.com playlist link): the page carries the playlist's songs as data, so no
//! sign-in or key is needed. A very long playlist's page may show only its first part;
//! the page then says how many of how many it holds.

use anyhow::{Context, Result, bail};
use serde_json::Value;

use super::spotify::{Entry, Playlist, Source, Track};
use crate::ytmapi::between;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// A music.apple.com link's path, split at its slashes: `/us/playlist/name/pl.…`.
pub fn parse(parts: &[&str]) -> Result<Source> {
    let at = parts.iter().position(|p| *p == "playlist").context(crate::tr!("transfer-error-not-playlist-link"))?;
    if parts.first() == Some(&"library") {
        // A playlist in someone's library, not shared: only its owner can open it.
        bail!(crate::tr!("transfer-error-apple-share"));
    }
    let storefront = parts[..at].iter().find(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic())).map_or("us", |s| s);
    let id = parts[at + 1..].iter().rev().find(|p| p.starts_with("pl.")).context(crate::tr!("transfer-error-not-playlist-link"))?;
    Ok(Source::Apple { storefront: storefront.to_ascii_lowercase(), id: (*id).to_owned() })
}

/// The playlist as its page holds it: name, curator, cover, the size it says, and the songs.
struct Page {
    name: String,
    curator: String,
    art: Option<String>,
    count: Option<usize>,
    items: Vec<Value>,
}

async fn page(storefront: &str, id: &str) -> Result<Page> {
    let http = crate::proxy::apply(reqwest::Client::builder())
        .user_agent(UA)
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(20))
        .build()?;
    let resp = http.get(format!("https://music.apple.com/{storefront}/playlist/{id}")).header("Accept-Language", "en").send().await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        bail!(crate::tr!("transfer-error-apple-not-found"));
    }
    let html = resp.error_for_status().context("Apple Music didn't answer")?.text().await?;
    let data = between(&html, r#"<script type="application/json" id="serialized-server-data">"#, "</script>").context(crate::tr!("transfer-error-apple-not-found"))?;
    let data: Value = serde_json::from_str(data).context("Apple Music's page has changed")?;
    parse_page(&data)
}

fn parse_page(data: &Value) -> Result<Page> {
    let sections = data["data"][0]["data"]["sections"].as_array().context(crate::tr!("transfer-error-apple-not-found"))?;
    let of_kind = |kind: &str| sections.iter().find(|s| s["itemKind"] == kind).and_then(|s| s["items"].as_array());
    let header = of_kind("containerDetailHeaderLockup").and_then(|i| i.first()).context(crate::tr!("transfer-error-apple-not-found"))?;
    let items = of_kind("trackLockup").cloned().unwrap_or_default();
    // The size comes as a string ("50") or a number.
    let count = header["trackCount"].as_u64().or_else(|| header["trackCount"].as_str()?.parse().ok()).map(|n| n as usize);
    Ok(Page {
        name: header["title"].as_str().unwrap_or_default().trim().to_owned(),
        curator: header["subtitleLinks"][0]["title"].as_str().unwrap_or_default().to_owned(),
        art: art(&header["artwork"]),
        count,
        items,
    })
}

/// A cover, about 60 px: the artwork's address has the size left open.
fn art(artwork: &Value) -> Option<String> {
    let url = artwork["dictionary"]["url"].as_str()?;
    Some(url.replace("{w}", "60").replace("{h}", "60").replace("{f}", "jpg"))
}

/// A playlist's name, curator, size and cover. When the page holds fewer songs than the
/// playlist has, the size is what can be copied, and the curator line says so.
pub async fn info(storefront: &str, id: &str) -> Result<Entry> {
    let p = page(storefront, id).await?;
    let shown = p.items.iter().filter_map(parse_track).count();
    let owner = match p.count {
        Some(total) if total > p.items.len() => {
            let note = crate::tr!("transfer-apple-partial", shown = shown, total = total);
            if p.curator.is_empty() { note } else { format!("{} · {note}", p.curator) }
        }
        _ => p.curator,
    };
    Ok(Entry { source: Source::Apple { storefront: storefront.to_owned(), id: id.to_owned() }, name: p.name, owner, count: Some(shown), art: p.art })
}

pub async fn playlist(storefront: &str, id: &str, on_progress: impl Fn(usize, usize)) -> Result<Playlist> {
    let p = page(storefront, id).await?;
    if let Some(total) = p.count.filter(|&t| t > p.items.len()) {
        log::warn!("apple music {id}: the page holds {} of {total} songs", p.items.len());
    }
    let mut tracks = Vec::with_capacity(p.items.len());
    let mut skipped = 0;
    for item in &p.items {
        match parse_track(item) {
            Some(t) => tracks.push(t),
            None => skipped += 1,
        }
    }
    on_progress(tracks.len(), tracks.len());
    anyhow::ensure!(!tracks.is_empty(), crate::tr!("transfer-error-empty"));
    let name = if p.name.is_empty() { "Apple Music".to_owned() } else { p.name };
    Ok(Playlist { name, tracks, skipped })
}

fn parse_track(item: &Value) -> Option<Track> {
    // Songs and music videos; anything else in a playlist isn't something to copy.
    if !matches!(item["contentDescriptor"]["kind"].as_str(), Some("song" | "musicVideo" | "music-video") | None) {
        return None;
    }
    let name = item["title"].as_str()?.trim();
    // Each artist on their own, as their links; else the line that joins them.
    let mut artists: Vec<String> = item["subtitleLinks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["title"].as_str())
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_owned)
        .collect();
    if artists.is_empty() {
        artists = item["artistName"].as_str().into_iter().flat_map(|s| s.split([',', '&'])).map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned).collect();
    }
    (!name.is_empty() && !artists.is_empty()).then(|| Track {
        name: name.to_owned(),
        artists,
        local: false,
        art: art(&item["artwork"]),
        duration: item["duration"].as_u64().map(|ms| ((ms + 500) / 1000) as u32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn links() {
        let s = |parts: &[&str]| parse(parts).ok();
        let want = Some(Source::Apple { storefront: "us".into(), id: "pl.f4d106fed2bd41149aaacabb233eb5eb".into() });
        assert_eq!(s(&["us", "playlist", "todays-hits", "pl.f4d106fed2bd41149aaacabb233eb5eb"]), want);
        assert_eq!(s(&["us", "playlist", "pl.f4d106fed2bd41149aaacabb233eb5eb"]), want);
        assert_eq!(s(&["de", "playlist", "mine", "pl.u-8aAVZAzCoJxaPd"]), Some(Source::Apple { storefront: "de".into(), id: "pl.u-8aAVZAzCoJxaPd".into() }));
        assert!(s(&["library", "playlist", "p.abc"]).is_none());
        assert!(s(&["us", "album", "x", "1440857781"]).is_none());
    }

    #[test]
    fn a_page() {
        let data = json!({"data": [{"data": {"sections": [
            {"itemKind": "containerDetailHeaderLockup", "items": [{"title": "Today's Hits", "trackCount": "3", "subtitleLinks": [{"title": "Apple Music Hits"}],
                "artwork": {"dictionary": {"url": "https://is1-ssl.mzstatic.com/x/{w}x{h}bb.{f}"}}}]},
            {"itemKind": "trackLockup", "items": [
                {"title": "BbY WOW", "duration": 225835, "contentDescriptor": {"kind": "song"}, "artistName": "KAROL G, Judeline & rusowsky",
                    "subtitleLinks": [{"title": "KAROL G"}, {"title": "Judeline"}, {"title": "rusowsky"}]},
                {"title": "Solo", "duration": 1000, "artistName": "A & B"},
            ]},
        ]}}]});
        let p = parse_page(&data).unwrap();
        assert_eq!((p.name.as_str(), p.curator.as_str(), p.count), ("Today's Hits", "Apple Music Hits", Some(3)));
        assert_eq!(p.art.as_deref(), Some("https://is1-ssl.mzstatic.com/x/60x60bb.jpg"));
        let tracks: Vec<Track> = p.items.iter().filter_map(parse_track).collect();
        assert_eq!(tracks[0].artists, ["KAROL G", "Judeline", "rusowsky"]);
        assert_eq!(tracks[0].duration, Some(226));
        assert_eq!(tracks[1].artists, ["A", "B"]);
    }

    /// Live: reads a public playlist's page (`cargo test -- --ignored apple_live --nocapture`).
    #[tokio::test]
    #[ignore]
    async fn apple_live() {
        let e = info("us", "pl.d25f5d1181894928af76c85c967f8f31").await.unwrap();
        println!("{} · {} · {:?} songs", e.name, e.owner, e.count);
        let p = playlist("us", "pl.d25f5d1181894928af76c85c967f8f31", |_, _| {}).await.unwrap();
        println!("{} songs, first {} by {:?}, {:?} s", p.tracks.len(), p.tracks[0].name, p.tracks[0].artists, p.tracks[0].duration);
        assert!(p.tracks.len() >= 90);
        assert!(p.tracks.iter().all(|t| t.duration.is_some()));
    }
}
