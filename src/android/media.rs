//! Android: the song in Android's media controls (the notification's player, the media
//! panel, the lock screen, headset and Bluetooth buttons), through a MediaSession that
//! `MediaBridge` (android/java) keeps. The same calls as souvlaki's `MediaControls`, which
//! `crate::media` uses on the desktop; its buttons come back as souvlaki's events.

use std::time::Duration;

use jni::objects::{JString, JValue};
use souvlaki::{LoopStatus, MediaControlEvent, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};

use super::with_java;

#[derive(Debug)]
pub struct Error(#[allow(dead_code)] String);

pub struct MediaControls;

impl MediaControls {
    pub fn new(_config: PlatformConfig) -> Result<Self, Error> {
        Ok(MediaControls)
    }

    /// `handler` gets the buttons pressed, on a thread of its own that asks the activity
    /// for them ten times a second.
    pub fn attach<F>(&mut self, handler: F) -> Result<(), Error>
    where
        F: Fn(MediaControlEvent) + Send + 'static,
    {
        std::thread::Builder::new()
            .name("media-buttons".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(100));
                    let events = with_java(|env, activity| {
                        let v = env.call_method(activity, "ytmTakeMediaEvents", "()Ljava/lang/String;", &[])?.l()?;
                        if v.is_null() {
                            return Ok(None);
                        }
                        Ok(Some(String::from(env.get_string(&JString::from(v))?)))
                    });
                    let Ok(Some(events)) = events else { continue };
                    for line in events.lines() {
                        if let Some(ev) = parse(line) {
                            handler(ev);
                        }
                    }
                }
            })
            .map_err(|e| Error(e.to_string()))?;
        Ok(())
    }

    pub fn set_metadata(&mut self, m: MediaMetadata) -> Result<(), Error> {
        with_java(|env, activity| {
            let title = env.new_string(m.title.unwrap_or(""))?;
            let artist = env.new_string(m.artist.unwrap_or(""))?;
            let album = env.new_string(m.album.unwrap_or(""))?;
            let cover = env.new_string(m.cover_url.unwrap_or(""))?;
            let ms = m.duration.map_or(-1, |d| d.as_millis() as i64);
            env.call_method(
                activity,
                "ytmMediaMetadata",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J)V",
                &[JValue::Object(&title), JValue::Object(&artist), JValue::Object(&album), JValue::Object(&cover), JValue::Long(ms)],
            )?;
            Ok(())
        })
        .map_err(|e| Error(format!("{e:#}")))
    }

    pub fn set_playback(&mut self, p: MediaPlayback) -> Result<(), Error> {
        // 0 stopped, 1 paused, 2 playing.
        let (state, at) = match p {
            MediaPlayback::Stopped => (0, None),
            MediaPlayback::Paused { progress } => (1, progress),
            MediaPlayback::Playing { progress } => (2, progress),
        };
        let ms = at.map_or(-1, |MediaPosition(d)| d.as_millis() as i64);
        with_java(|env, activity| {
            env.call_method(activity, "ytmMediaPlayback", "(IJ)V", &[JValue::Int(state), JValue::Long(ms)])?;
            Ok(())
        })
        .map_err(|e| Error(format!("{e:#}")))
    }

    /// Shuffle and repeat, for the floating player's buttons.
    pub fn set_shuffle(&mut self, on: bool) -> Result<(), Error> {
        self.modes(Some(on), None)
    }

    pub fn set_loop_status(&mut self, status: LoopStatus) -> Result<(), Error> {
        self.modes(None, Some(status))
    }

    /// -1: unchanged. Repeat: 0 off, 1 all, 2 one.
    fn modes(&mut self, shuffle: Option<bool>, repeat: Option<LoopStatus>) -> Result<(), Error> {
        let shuffle = shuffle.map_or(-1, |on| on as i32);
        let repeat = repeat.map_or(-1, |r| match r {
            LoopStatus::None => 0,
            LoopStatus::Playlist => 1,
            LoopStatus::Track => 2,
        });
        with_java(|env, activity| {
            env.call_method(activity, "ytmMediaModes", "(II)V", &[JValue::Int(shuffle), JValue::Int(repeat)])?;
            Ok(())
        })
        .map_err(|e| Error(format!("{e:#}")))
    }
}

fn parse(line: &str) -> Option<MediaControlEvent> {
    Some(match line {
        "play" => MediaControlEvent::Play,
        "pause" => MediaControlEvent::Pause,
        "toggle" => MediaControlEvent::Toggle,
        "next" => MediaControlEvent::Next,
        "prev" => MediaControlEvent::Previous,
        "stop" => MediaControlEvent::Stop,
        "quit" => MediaControlEvent::Quit,
        "shuffle:1" => MediaControlEvent::SetShuffle(true),
        "shuffle:0" => MediaControlEvent::SetShuffle(false),
        "repeat:0" => MediaControlEvent::SetLoopStatus(LoopStatus::None),
        "repeat:1" => MediaControlEvent::SetLoopStatus(LoopStatus::Playlist),
        "repeat:2" => MediaControlEvent::SetLoopStatus(LoopStatus::Track),
        // A remote's fast-forward and rewind keys: 10 seconds a press.
        "ff" => MediaControlEvent::SeekBy(SeekDirection::Forward, Duration::from_secs(10)),
        "rew" => MediaControlEvent::SeekBy(SeekDirection::Backward, Duration::from_secs(10)),
        _ => {
            let ms: u64 = line.strip_prefix("seek:")?.parse().ok()?;
            MediaControlEvent::SetPosition(MediaPosition(Duration::from_millis(ms)))
        }
    })
}
