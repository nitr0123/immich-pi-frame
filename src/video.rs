//! Live Photo / video playback.
//!
//! The clip is fetched from Immich's `/video/playback` (server-transcoded H.264
//! is required — the BCM2835 has no HEVC decoder). We feed it through
//! `decodebin` (auto-selects the hardware H.264 decoder) and apply a
//! `videoflip` so the MP4's display-matrix rotation is honoured, then scan out
//! via `kmssink`. Around playback we drop/re-acquire DRM master so kmssink can
//! own the display, then restore our still image.

use std::process::Command;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::display::Display;

pub struct VideoConfig {
    pub gst_launch: String,
    pub clip_tmp: String,
    pub timeout_secs: u64,
    /// videoflip method: automatic | none | clockwise | counterclockwise |
    /// rotate-180 | horizontal-flip | vertical-flip
    pub flip: String,
}

impl VideoConfig {
    pub fn from_config(cfg: &Config) -> Self {
        VideoConfig {
            gst_launch: cfg.gst_launch.clone(),
            clip_tmp: cfg.clip_tmp.clone(),
            timeout_secs: 30,
            flip: std::env::var("FRAME_VIDEO_FLIP").unwrap_or_else(|_| "automatic".to_string()),
        }
    }
}

pub fn play_clip(bytes: &[u8], cfg: &VideoConfig, display: &mut dyn Display) -> Result<(), String> {
    std::fs::write(&cfg.clip_tmp, bytes).map_err(|e| format!("write clip: {e}"))?;
    eprintln!(
        "video: clip {} bytes -> {}",
        bytes.len(),
        cfg.clip_tmp
    );

    display
        .release_for_external()
        .map_err(|e| format!("release display: {e}"))?;

    let gst_result = run_gst(cfg);

    let resume_result = display
        .resume_after_external()
        .map_err(|e| format!("resume display: {e}"));

    if gst_result.is_ok() {
        let _ = std::fs::remove_file(&cfg.clip_tmp);
    }

    gst_result?;
    resume_result?;
    Ok(())
}

fn run_gst(cfg: &VideoConfig) -> Result<(), String> {
    use std::io::Read;
    use std::process::Stdio;

    let mut cmd = Command::new(&cfg.gst_launch);
    cmd.arg("-q")
        .arg("filesrc")
        .arg(format!("location={}", cfg.clip_tmp))
        .arg("!")
        .arg("decodebin")
        .arg("!")
        .arg("videoconvert")
        .arg("!")
        .arg("videoflip")
        .arg(format!("method={}", cfg.flip))
        .arg("!")
        .arg("kmssink")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", cfg.gst_launch))?;

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if start.elapsed() >= Duration::from_secs(cfg.timeout_secs) {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(format!("wait for gstreamer: {e}")),
        }
    };

    let mut err = String::new();
    if let Some(mut se) = child.stderr.take() {
        let _ = se.read_to_string(&mut err);
    }
    let err = err.trim();

    match status {
        Some(s) if s.success() => Ok(()),
        Some(s) => Err(format!("gstreamer {s}: {err}")),
        None => Err(format!("gstreamer timed out: {err}")),
    }
}
