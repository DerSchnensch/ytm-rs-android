//! Settings kept in step across your devices, through your account: they're kept in the
//! description of a private playlist of yours, which every device signed in to it reads
//! and writes. YouTube Music has no other place an app can keep its own things.
//!
//! Each setting carries when it was last changed, so a change made on any device wins
//! over older ones, setting by setting, whichever device saves first. A device that
//! never synced takes the account's settings rather than putting its own over them.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::model::Target;
use crate::ytmapi::Api;

/// The playlist's title: how a device finds it, and how this app knows to hide it.
pub const TITLE: &str = "ytm-rs settings";
/// What the playlist says to someone who comes across it.
const NOTE: &str = "Settings for ytm-rs, kept in step between your devices. Please don't edit or delete this playlist.";
/// Where the settings start in the description.
const MARK: &str = "ytmrs1:";
/// YouTube Music takes descriptions up to 5000 characters.
const ROOM: usize = 4900;
/// Settings left out, in this order, when all of them don't fit.
const DROPPABLE: [&str; 3] = ["lyric_song_offsets", "list_sorts", "pinned_playlists"];

/// Each setting's value, and when it was changed (unix ms; 0: never changed here).
pub type Stamped = BTreeMap<String, (String, u64)>;

#[derive(Serialize, Deserialize)]
struct Stored {
    v: u32,
    s: Stamped,
}

/// The description holding `s`: a note, then the settings, compressed.
pub fn encode(s: &Stamped) -> Option<String> {
    let mut s = s.clone();
    let mut drop = DROPPABLE.iter();
    loop {
        let json = serde_json::to_vec(&Stored { v: 1, s: s.clone() }).ok()?;
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(&json).ok()?;
        let packed = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(z.finish().ok()?);
        let text = format!("{NOTE}\n\n{MARK}{packed}");
        if text.chars().count() <= ROOM {
            return Some(text);
        }
        let key = drop.next()?;
        log::info!("settings sync: {key} left out, too big to keep");
        s.remove(*key);
    }
}

/// The settings in a description written by [`encode`].
pub fn decode(description: &str) -> Option<Stamped> {
    let (_, packed) = description.split_once(MARK)?;
    let packed: String = packed.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(packed).ok()?;
    let mut json = Vec::new();
    // A setting is small: this much is someone else's doing.
    flate2::read::DeflateDecoder::new(bytes.as_slice()).take(1 << 20).read_to_end(&mut json).ok()?;
    let stored: Stored = serde_json::from_slice(&json).ok()?;
    (stored.v == 1).then_some(stored.s)
}

/// Setting by setting, the one changed last; the account's on a tie.
pub fn merge(account: &Stamped, here: &Stamped) -> Stamped {
    let mut out = account.clone();
    for (k, (v, at)) in here {
        if out.get(k).is_none_or(|(_, theirs)| at > theirs) {
            out.insert(k.clone(), (v.clone(), *at));
        }
    }
    out
}

/// One round with the account: finds (or makes) the playlist, merges `here` into what it
/// holds, saves that when it changed, and says the playlist and what it holds now.
pub async fn round(api: &Api, known: Option<String>, here: Stamped) -> anyhow::Result<(String, Stamped)> {
    let found = match known {
        Some(id) => match crate::ytm::playlist(api, &id, true, Some(0)).await {
            Ok(c) => Some((id, c.description)),
            // Deleted, say: looked for again.
            Err(e) => {
                log::info!("settings sync: the settings playlist didn't load ({e:#}); looking for it");
                find(api).await?
            }
        },
        None => find(api).await?,
    };
    let (id, account) = match found {
        Some((id, description)) => (Some(id), description.as_deref().and_then(decode).unwrap_or_default()),
        None => (None, Stamped::new()),
    };
    let merged = merge(&account, &here);
    if id.is_some() && merged == account {
        return Ok((id.unwrap_or_default(), merged));
    }
    let description = encode(&merged).ok_or_else(|| anyhow::anyhow!("the settings don't fit in a playlist's description"))?;
    let id = match id {
        Some(id) => id,
        None => {
            log::info!("settings sync: making the settings playlist");
            crate::ytm::create_playlist(api, TITLE, None).await?
        }
    };
    crate::ytm::edit_playlist(api, &id, TITLE, &description, None).await?;
    Ok((id, merged))
}

/// The settings playlist among your playlists, with its description.
async fn find(api: &Api) -> anyhow::Result<Option<(String, Option<String>)>> {
    let lists = crate::ytm::saved_playlists(api).await?;
    let Some(id) = lists.iter().find_map(|c| match &c.target {
        Target::Playlist(id) if c.title == TITLE => Some(id.clone()),
        _ => None,
    }) else {
        return Ok(None);
    };
    let c = crate::ytm::playlist(api, &id, true, Some(0)).await?;
    Ok(Some((id, c.description)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamped(pairs: &[(&str, &str, u64)]) -> Stamped {
        pairs.iter().map(|(k, v, at)| ((*k).to_owned(), ((*v).to_owned(), *at))).collect()
    }

    #[test]
    fn settings_read_back_from_the_description() {
        let s = stamped(&[("theme", "midnight", 5), ("gapless", "1", 0)]);
        let text = encode(&s).unwrap();
        assert!(text.starts_with(NOTE));
        assert_eq!(decode(&text), Some(s));
        assert_eq!(decode("someone's own playlist"), None);
    }

    #[test]
    fn the_last_change_wins_setting_by_setting() {
        let account = stamped(&[("theme", "midnight", 10), ("eq", "1", 3), ("mono", "0", 0)]);
        let here = stamped(&[("theme", "classic", 4), ("eq", "0", 7), ("mono", "1", 0), ("visualizer", "1", 0)]);
        let m = merge(&account, &here);
        assert_eq!(m["theme"].0, "midnight");
        assert_eq!(m["eq"].0, "0");
        // Never changed on either: a device new to sync takes the account's.
        assert_eq!(m["mono"].0, "0");
        assert_eq!(m["visualizer"].0, "1");
    }

    #[test]
    fn what_doesnt_fit_is_left_out() {
        let mut s = stamped(&[("theme", "midnight", 1)]);
        // Noise that won't compress, well past the room there is.
        let mut x = 0x2545_f491_u32;
        let noise: String = (0..20_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                char::from(b'a' + (x % 26) as u8)
            })
            .collect();
        s.insert("lyric_song_offsets".into(), (noise, 1));
        let text = encode(&s).unwrap();
        assert!(text.chars().count() <= ROOM);
        let back = decode(&text).unwrap();
        assert!(back.contains_key("theme") && !back.contains_key("lyric_song_offsets"));
    }
}
