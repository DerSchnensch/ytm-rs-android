//! Android: "Sign in with Google" and "Sign in to Spotify".
//!
//! The desktop opens the sign-in page in a webview window in a child process. On
//! Android the page opens in `LoginActivity` (android/java), a WebView activity of
//! the app's own, which hands the session cookies back through JNI
//! (`super::android::login_*`).

use std::path::PathBuf;

/// Which sign-in.
#[derive(Clone, Copy)]
pub enum Site {
    /// youtube.com, for YouTube Music.
    Google,
    /// open.spotify.com, for the Spotify transfer.
    Spotify,
}

impl Site {
    pub fn start(self) -> &'static str {
        match self {
            // YouTube's own sign-in flow, which lands on YouTube Music once signed in.
            Site::Google => "https://accounts.google.com/ServiceLogin?ytbridge=1&service=youtube&uilel=3&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Dm%26hl%3Den%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F",
            Site::Spotify => "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
        }
    }

    /// Where the flow lands once signed in.
    pub fn home(self) -> &'static str {
        match self {
            Site::Google => "https://music.youtube.com/",
            Site::Spotify => "https://open.spotify.com/",
        }
    }

    /// The cookie that only a signed-in session has.
    pub fn session_cookie(self) -> &'static str {
        match self {
            Site::Google => "SAPISID",
            Site::Spotify => "sp_dc",
        }
    }
}

pub enum Outcome {
    /// Google: the `Cookie` header value for youtube.com. Spotify: the `sp_dc` cookie's value.
    Cookie(String),
    Cancelled,
    Failed(String),
}

#[allow(dead_code)]
pub const FLAG: &str = "--login";
#[allow(dead_code)]
pub const SPOTIFY_FLAG: &str = "--login-spotify";

/// Show the sign-in page; `done` is called exactly once.
pub fn spawn(site: Site, _profile_dir: PathBuf, done: impl FnOnce(Outcome) + Send + 'static) {
    std::thread::Builder::new()
        .name("login".into())
        .spawn(move || done(crate::android::sign_in(site)))
        .expect("spawn login thread");
}

#[allow(dead_code)]
pub fn log_stderr(_window: &'static str, _stderr: impl std::io::Read + Send + 'static) {}

#[allow(dead_code)]
pub fn webkit_env(_cmd: &mut std::process::Command) {}

#[allow(dead_code)]
pub fn child_main(_site: Site, _profile_dir: PathBuf) {}

/// Sign out: the WebView's cookies go too, so the next sign-in starts fresh.
pub fn forget(profile_dir: &std::path::Path) {
    let _ = std::fs::remove_dir_all(profile_dir);
    crate::android::clear_web_cookies();
}
