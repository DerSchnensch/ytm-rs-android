//! A list of songs to copy, pasted or opened from a file: one song a line ("Artist -
//! Title"), or a spreadsheet export (CSV or tab-separated) from Exportify, TuneMyMusic,
//! Soundiiz, iTunes and the like, whatever service it came from.

use super::spotify::Track;

/// The songs in `text`. Lines that hold no song (blank ones, a header) are left out.
pub fn parse(text: &str) -> Vec<Track> {
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    let Some(first) = lines.first() else { return Vec::new() };
    if let Some(table) = Table::from_header(first) {
        return lines[1..].iter().filter_map(|l| table.track(l)).collect();
    }
    lines.iter().filter_map(|l| plain(l)).collect()
}

/// A hash of the list, to file its progress under: the same list is the same transfer.
pub fn key(tracks: &[Track]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for t in tracks {
        t.name.hash(&mut h);
        t.artists.hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// One "Artist - Title" line (a leading "12." or "12)" left out). Without a dash, the
/// whole line is the title, and the search goes by it alone.
fn plain(line: &str) -> Option<Track> {
    let line = line.trim();
    let line = match line.find(|c: char| !c.is_ascii_digit()) {
        Some(i) if i > 0 && matches!(line[i..].chars().next(), Some('.' | ')')) => line[i + 1..].trim_start(),
        _ => line,
    };
    let (artist, title) = [" - ", " – ", " — ", "\t"]
        .iter()
        .find_map(|sep| line.split_once(sep))
        .map_or(("", line), |(a, t)| (a.trim(), t.trim()));
    let title = title.trim_matches('"').trim();
    (!title.is_empty()).then(|| Track { name: title.to_owned(), artists: split_artists(artist), local: false, art: None, duration: None })
}

fn split_artists(s: &str) -> Vec<String> {
    s.split([',', ';']).map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned).collect()
}

/// A spreadsheet's columns, found by their names in the first line.
struct Table {
    sep: char,
    title: usize,
    artist: Option<usize>,
    /// The length's column, and whether it's in milliseconds.
    length: Option<(usize, bool)>,
}

impl Table {
    fn from_header(line: &str) -> Option<Self> {
        let sep = ['\t', ',', ';'].into_iter().max_by_key(|&s| line.matches(s).count()).filter(|&s| line.contains(s))?;
        let names: Vec<String> = split_row(line, sep).iter().map(|c| c.trim().to_lowercase()).collect();
        let find = |wanted: &[&str]| names.iter().position(|n| wanted.contains(&n.as_str()));
        let title = find(&["track name", "title", "track title", "song", "song name", "name", "track"])?;
        let artist = find(&["artist name(s)", "artist name", "artist", "artists", "artist(s)", "creator"]).or_else(|| names.iter().position(|n| n.contains("artist")));
        let length = names
            .iter()
            .position(|n| n.contains("duration") || n == "time" || n == "length")
            .map(|i| (i, names[i].contains("ms") || names[i].contains("milli")));
        Some(Self { sep, title, artist, length })
    }

    fn track(&self, line: &str) -> Option<Track> {
        let cells = split_row(line, self.sep);
        let cell = |i: usize| cells.get(i).map(|c| c.trim()).unwrap_or_default();
        let name = cell(self.title);
        if name.is_empty() {
            return None;
        }
        let artists = self.artist.map(|i| split_artists(cell(i))).unwrap_or_default();
        let duration = self.length.and_then(|(i, ms)| {
            let v = cell(i);
            // "3:45", or a number: seconds, or milliseconds when the column says so (or it's
            // too long to be seconds).
            if let Some((m, s)) = v.split_once(':') {
                return Some(m.trim().parse::<u32>().ok()? * 60 + s.trim().parse::<u32>().ok()?);
            }
            let n: f64 = v.parse().ok()?;
            Some(if ms || n > 10_000.0 { (n / 1000.0).round() as u32 } else { n.round() as u32 })
        });
        Some(Track { name: name.to_owned(), artists, local: false, art: None, duration })
    }
}

/// A row's cells, quotes as spreadsheets write them ("a, b" is one cell; "" is a quote).
fn split_row(line: &str, sep: char) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let cell = cells.last_mut().unwrap();
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if quoted || cell.trim().is_empty() => quoted = !quoted,
            c if c == sep && !quoted => cells.push(String::new()),
            c => cell.push(c),
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(text: &str) -> Vec<(String, Vec<String>, Option<u32>)> {
        parse(text).into_iter().map(|t| (t.name, t.artists, t.duration)).collect()
    }

    #[test]
    fn plain_lines() {
        let got = pairs("Daft Punk - One More Time\n\n2. The Weeknd – Blinding Lights\nOnly a title\n10) Kendrick Lamar, SZA - All The Stars\n");
        assert_eq!(got, vec![
            ("One More Time".into(), vec!["Daft Punk".into()], None),
            ("Blinding Lights".into(), vec!["The Weeknd".into()], None),
            ("Only a title".into(), vec![], None),
            ("All The Stars".into(), vec!["Kendrick Lamar".into(), "SZA".into()], None),
        ]);
    }

    #[test]
    fn a_title_with_a_dash_keeps_it() {
        assert_eq!(pairs("Artist - Song - Remastered 2011")[0].0, "Song - Remastered 2011");
    }

    #[test]
    fn exportify_csv() {
        let csv = "\u{feff}\"Track URI\",\"Track Name\",\"Artist Name(s)\",\"Album Name\",\"Duration (ms)\"\n\"spotify:track:1\",\"Hello, World\",\"A, B\",\"X\",\"215000\"\n";
        assert_eq!(pairs(csv), vec![("Hello, World".into(), vec!["A".into(), "B".into()], Some(215))]);
    }

    #[test]
    fn tunemymusic_and_soundiiz_csv() {
        let tmm = "Track name,Artist name,Album,Playlist name,Type,ISRC\n\"Song \"\"Quoted\"\"\",Someone,Album,Mine,Playlist,USX\n";
        assert_eq!(pairs(tmm), vec![("Song \"Quoted\"".into(), vec!["Someone".into()], None)]);
        let soundiiz = "title;artist;album;isrc\nTitle One;Artist One;Album;X\n";
        assert_eq!(pairs(soundiiz), vec![("Title One".into(), vec!["Artist One".into()], None)]);
    }

    #[test]
    fn itunes_export() {
        let txt = "Name\tArtist\tComposer\tAlbum\tTime\nSong\tSinger\t\tRecord\t245\n";
        assert_eq!(pairs(txt), vec![("Song".into(), vec!["Singer".into()], Some(245))]);
    }

    #[test]
    fn the_same_list_has_the_same_key() {
        let a = parse("A - B\nC - D");
        assert_eq!(key(&a), key(&parse("A - B\r\nC - D\n")));
        assert_ne!(key(&a), key(&parse("A - B")));
    }
}
