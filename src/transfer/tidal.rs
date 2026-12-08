//! Tidal playlists, from their public embed player (what a website shows for a shared
//! tidal.com playlist): the player's page lists the songs, so no sign-in or key is needed.
//! It lists the first 50 songs only; the playlist's share page says how many it has, so
//! a longer one says how many of how many can be copied.

use anyhow::{Context, Result, bail};
use serde_json::Value;

use super::spotify::{Entry, Playlist, Source, Track};
use crate::ytmapi::between;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// A tidal.com link's path, split at its slashes: `/browse/playlist/<uuid>`,
/// `/playlist/<uuid>`, or the embed player's `/playlists/<uuid>`.
pub fn parse(parts: &[&str]) -> Result<Source> {
    let at = parts.iter().position(|p| matches!(*p, "playlist" | "playlists")).context(crate::tr!("transfer-error-not-playlist-link"))?;
    match parts.get(at + 1) {
        Some(id) if is_uuid(id) => Ok(Source::Tidal(id.to_ascii_lowercase())),
        _ => bail!(crate::tr!("transfer-error-not-playlist-link")),
    }
}

/// A playlist's id: 36 characters, hex digits in five dash-separated groups.
fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.split('-').map(str::len).eq([8, 4, 4, 4, 12]) && s.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
}

fn http() -> Result<reqwest::Client> {
    Ok(crate::proxy::apply(reqwest::Client::builder())
        .user_agent(UA)
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(20))
        .build()?)
}

async fn get(http: &reqwest::Client, url: &str) -> Result<String> {
    let resp = http.get(url).header("Accept-Language", "en").send().await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        bail!(crate::tr!("transfer-error-tidal-not-found"));
    }
    Ok(resp.error_for_status().context("Tidal didn't answer")?.text().await?)
}

/// The playlist as the embed player holds it.
struct Page {
    name: String,
    curator: String,
    art: Option<String>,
    tracks: Vec<Track>,
    skipped: usize,
}

/// The embed player's page, and the playlist's size from its share page ("… - 223
/// items"), read at once. The size is a nicety: without it, the songs listed are all.
async fn page(id: &str) -> Result<(Page, Option<usize>)> {
    let http = http()?;
    let (embed, share) = (format!("https://embed.tidal.com/playlists/{id}"), format!("https://tidal.com/playlist/{id}"));
    let (embed, share) = tokio::join!(get(&http, &embed), get(&http, &share));
    let page = parse_page(&embed?)?;
    let total = share.ok().and_then(|s| size(&s));
    Ok((page, total))
}

/// The size the share page's description gives: "Playlist - Name - 223 items".
fn size(share: &str) -> Option<usize> {
    let desc = between(share, r#"og:description" content=""#, "\"")?;
    let before = desc.trim_end().strip_suffix("items")?.trim_end();
    before.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

fn parse_page(html: &str) -> Result<Page> {
    if !html.contains("<list-item ") {
        bail!(crate::tr!("transfer-error-tidal-not-found"));
    }
    let name = between(html, r#"<h1 class="media-album""#, "</h1>").and_then(|h| h.trim_end().trim_end_matches("</a>").rsplit_once('>')).map(|(_, n)| unescape(n.trim())).unwrap_or_default();
    // Tidal's own playlists name their curator; a member's says only "User".
    let curator = between(html, r#"<span class="media-artist""#, "</span>").and_then(|s| s.rsplit_once('>')).map(|(_, n)| unescape(n.trim())).filter(|c| c != "User").unwrap_or_default();
    let art = between(html, r#"<img class="cover-art" src=""#, "\"").map(str::to_owned);
    // Each song's cover, by its id, from the data the player hands the phone's media controls.
    let covers: Value = between(html, "window.tidalMediaSessionMetadata=", ";\n").and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    let mut tracks = Vec::new();
    let mut skipped = 0;
    for row in html.split("<list-item ").skip(1) {
        let row = row.split("</list-item>").next().unwrap_or(row);
        match attr(row, "product-type") {
            Some("track" | "video") => match parse_track(row, &covers) {
                Some(t) => tracks.push(t),
                None => skipped += 1,
            },
            _ => {}
        }
    }
    Ok(Page { name, curator, art, tracks, skipped })
}

/// An attribute of the row's opening tag.
fn attr<'a>(row: &'a str, name: &str) -> Option<&'a str> {
    let tag = row.split('>').next()?;
    between(tag, &format!("{name}=\""), "\"")
}

fn parse_track(row: &str, covers: &Value) -> Option<Track> {
    let name = unescape(between(row, r#"<span slot="title">"#, "</span>")?.trim());
    // Each artist is a link of their own.
    let artists: Vec<String> = between(row, r#"<span slot="artist">"#, "</span>")
        .into_iter()
        .flat_map(|s| s.split("</a>"))
        .filter_map(|a| a.rsplit_once('>').map(|(_, n)| unescape(n.trim())))
        .filter(|a| !a.is_empty())
        .collect();
    let duration = between(row, r#"<time slot="duration">"#, "</time>").and_then(|t| {
        // "4:49", or "1:02:03" for a long one.
        t.trim().split(':').try_fold(0u32, |acc, p| Some(acc * 60 + p.parse::<u32>().ok()?))
    });
    let art = attr(row, "product-id").and_then(|id| covers[id]["artwork"].as_array()).and_then(|a| a.first()).and_then(|a| a["src"].as_str()).map(str::to_owned);
    (!name.is_empty() && !artists.is_empty()).then_some(Track { name, artists, local: false, art, duration })
}

/// The few entities Tidal's pages write in names.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let c = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A playlist's name, curator, size and cover. When the player lists fewer songs than
/// the playlist has, the size is what can be copied, and the curator line says so.
pub async fn info(id: &str) -> Result<Entry> {
    let (p, total) = page(id).await?;
    let shown = p.tracks.len();
    let owner = match total {
        Some(total) if total > shown + p.skipped => {
            let note = crate::tr!("transfer-partial", shown = shown, total = total);
            if p.curator.is_empty() { note } else { format!("{} · {note}", p.curator) }
        }
        _ => p.curator,
    };
    Ok(Entry { source: Source::Tidal(id.to_owned()), name: p.name, owner, count: Some(shown), art: p.art })
}

pub async fn playlist(id: &str, on_progress: impl Fn(usize, usize)) -> Result<Playlist> {
    let (p, total) = page(id).await?;
    if let Some(total) = total.filter(|&t| t > p.tracks.len() + p.skipped) {
        log::warn!("tidal {id}: the player lists {} of {total} songs", p.tracks.len() + p.skipped);
    }
    on_progress(p.tracks.len(), p.tracks.len());
    anyhow::ensure!(!p.tracks.is_empty(), crate::tr!("transfer-error-empty"));
    let name = if p.name.is_empty() { "Tidal".to_owned() } else { p.name };
    Ok(Playlist { name, tracks: p.tracks, skipped: p.skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "b8cb848e-9cd3-4e7f-9f0c-e7b435248f1d";

    #[test]
    fn links() {
        let want = Some(Source::Tidal(ID.into()));
        let s = |parts: &[&str]| parse(parts).ok();
        assert_eq!(s(&["browse", "playlist", ID]), want);
        assert_eq!(s(&["playlist", ID]), want);
        assert_eq!(s(&["playlists", "B8CB848E-9CD3-4E7F-9F0C-E7B435248F1D"]), want);
        assert!(s(&["browse", "album", "68639165"]).is_none());
        assert!(s(&["playlist", "not-an-id"]).is_none());
    }

    #[test]
    fn a_player_page() {
        let html = r#"<script>
    window.tidalMediaSessionMetadata={"161317":{"album":"Mezzanine","artist":"Massive Attack, Elizabeth Fraser","artwork":[{"sizes":"80x80","src":"https://resources.tidal.com/images/a/80x80.jpg","type":"image/jpeg"}],"title":"Teardrop"}};
    </script>
      <h1 class="media-album" title="Album: Rock &amp; Roll"><a href="https://tidal.com/playlist/x" target="_blank"> MQA&#x2F;192Khz (Romad&#39;s Guide)</a></h1>
      <span class="media-artist" title="Artist: User">User</span>
      <img class="cover-art" src="https://resources.tidal.com/images/c/160x160.jpg" srcset="">
      <list-item tabindex="1" product-id="x" product-type="playlist" ></list-item>
      <list-item tabindex="1" role="listitem" product-id="161317" product-type="track" >
          <span slot="index">47</span>
          <span slot="title">Teardrop</span>
          <span slot="artist"><a href="https://tidal.com/artist/9056" target="_blank">Massive Attack</a><a href="https://tidal.com/artist/3566027" target="_blank">Elizabeth Fraser</a></span>
          <time slot="duration">5:31</time>
        </list-item><list-item tabindex="1" role="listitem" product-id="2" product-type="track" >
          <span slot="title">Don&#39;t Stop</span>
          <span slot="artist"><a href="x">Fleetwood Mac</a></span>
          <time slot="duration">1:02:03</time>
        </list-item>"#;
        let p = parse_page(html).unwrap();
        assert_eq!((p.name.as_str(), p.curator.as_str(), p.skipped), ("MQA/192Khz (Romad's Guide)", "", 0));
        assert_eq!(p.art.as_deref(), Some("https://resources.tidal.com/images/c/160x160.jpg"));
        assert_eq!(p.tracks.len(), 2);
        assert_eq!(p.tracks[0].artists, ["Massive Attack", "Elizabeth Fraser"]);
        assert_eq!((p.tracks[0].duration, p.tracks[0].art.as_deref()), (Some(331), Some("https://resources.tidal.com/images/a/80x80.jpg")));
        assert_eq!((p.tracks[1].name.as_str(), p.tracks[1].duration, p.tracks[1].art.as_ref()), ("Don't Stop", Some(3723), None));
    }

    #[test]
    fn the_share_page_size() {
        assert_eq!(size(r#"<meta property="og:description" content="Playlist - 2024 - Best of - 223 items" />"#), Some(223));
        assert_eq!(size(r#"<meta property="og:description" content="Playlist - x" />"#), None);
    }

    /// Live: reads public playlists (`cargo test -- --ignored tidal_live --nocapture`).
    #[tokio::test]
    #[ignore]
    async fn tidal_live() {
        let e = info(ID).await.unwrap();
        println!("{} · {} · {:?} songs", e.name, e.owner, e.count);
        let p = playlist(ID, |_, _| {}).await.unwrap();
        println!("{} songs, first {} by {:?}, {:?} s", p.tracks.len(), p.tracks[0].name, p.tracks[0].artists, p.tracks[0].duration);
        assert!(p.tracks.len() >= 45 && p.tracks.iter().all(|t| t.duration.is_some()));
        // A long one: the player lists 50, and the note says of how many.
        let e = info("9ec7dd15-0020-43a7-a91f-768c80582c0c").await.unwrap();
        println!("{} · {} · {:?} songs", e.name, e.owner, e.count);
        assert!(e.owner.contains("of"));
    }
}
