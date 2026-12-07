//! Android: the lyrics service's verification needs a webview window, which the
//! Android build doesn't have yet; lyrics that need it are skipped.

use std::path::PathBuf;

#[allow(dead_code)]
pub const FLAG: &str = "--turnstile";

pub fn obtain(_profile_dir: PathBuf) -> anyhow::Result<String> {
    anyhow::bail!("lyrics verification isn't available on Android")
}

#[allow(dead_code)]
pub fn child_main(_profile_dir: PathBuf) {}
