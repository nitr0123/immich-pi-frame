//! Runtime configuration, entirely from environment variables so it works with
//! an OpenRC `conf.d` file on Alpine.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Base URL, no trailing slash, e.g. `http://192.168.1.10:2283`.
    pub immich_url: String,
    /// One API key per Immich account; their favourites are merged.
    pub api_keys: Vec<String>,
    /// Optional display names, parallel to `api_keys`, for logs only.
    pub users: Vec<String>,
    pub interval_secs: u64,
    pub fade_secs: f32,
    /// Night blanking window start `(HH, MM)`.
    pub off: Option<(u8, u8)>,
    /// Night blanking window end `(HH, MM)`.
    pub on: Option<(u8, u8)>,
    /// Explicit output size; `None` = auto-detect from the DRM connector.
    pub resolution: Option<(u32, u32)>,
    pub face_focus: bool,
    pub albums: Vec<String>,
    pub people: Vec<String>,
    pub source: String,
    pub favorites_only: bool,
    pub show_meta: bool,
    pub show_weather: bool,
    pub show_progress: bool,
    /// Experimental GPU plane-scaling for the photo.
    pub gpu: bool,
    pub weather_lat: Option<f64>,
    pub weather_lon: Option<f64>,
    pub headless: bool,
    /// Play Live Photo / video clips (requires GStreamer + kmssink on the Pi).
    pub video_enabled: bool,
    /// GStreamer launcher binary.
    pub gst_launch: String,
    /// Scratch file for downloaded clips (tmpfs recommended).
    pub clip_tmp: String,
    /// How often to re-fetch the favourites list (seconds).
    pub refresh_secs: u64,
    /// Draw colour bars instead of fetching photos (hardware bring-up).
    pub test_pattern: bool,
    /// Layout: single | splitview | portrait | landscape (Kiosk-style).
    pub layout: String,
    /// Image fit: contain | cover.
    pub image_fit: String,
    /// Blurred copy behind contained images.
    pub background_blur: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            immich_url: String::new(),
            api_keys: Vec::new(),
            users: Vec::new(),
            interval_secs: 60,
            fade_secs: 0.0,
            off: None,
            on: None,
            resolution: None,
            face_focus: true,
            albums: Vec::new(),
            people: Vec::new(),
            source: "favorites".to_string(),
            favorites_only: true,
            show_meta: true,
            show_weather: true,
            show_progress: false,
            gpu: false,
            weather_lat: None,
            weather_lon: None,
            headless: false,
            video_enabled: true,
            gst_launch: "gst-launch-1.0".to_string(),
            clip_tmp: "/dev/shm/immich-clip.mp4".to_string(),
            refresh_secs: 6 * 60 * 60,
            test_pattern: false,
            layout: "splitview".to_string(),
            image_fit: "contain".to_string(),
            background_blur: true,
        }
    }
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        Self::from_getter(|k| std::env::var(k).ok())
    }

    /// Parse from an arbitrary key/value source (used by tests).
    pub fn from_getter<F>(get: F) -> Result<Config, String>
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut cfg = Config::default();

        let url = get("IMMICH_URL").ok_or("IMMICH_URL is required")?;
        let url = url.trim().trim_end_matches('/').to_string();
        if url.is_empty() {
            return Err("IMMICH_URL is empty".into());
        }
        cfg.immich_url = url;

        let keys = get("IMMICH_API_KEY").ok_or("IMMICH_API_KEY is required")?;
        cfg.api_keys = split_csv(&keys);
        if cfg.api_keys.is_empty() {
            return Err("IMMICH_API_KEY is empty".into());
        }

        if let Some(users) = get("IMMICH_USERS") {
            cfg.users = split_csv(&users);
        }

        if let Some(v) = get("FRAME_INTERVAL") {
            cfg.interval_secs = parse_u64(&v, "FRAME_INTERVAL")?;
        }
        if let Some(v) = get("FRAME_FADE") {
            cfg.fade_secs = parse_f32(&v, "FRAME_FADE")?;
        }
        if let Some(v) = get("FRAME_OFF") {
            cfg.off = Some(parse_hhmm(&v, "FRAME_OFF")?);
        }
        if let Some(v) = get("FRAME_ON") {
            cfg.on = Some(parse_hhmm(&v, "FRAME_ON")?);
        }
        if let Some(v) = get("FRAME_SIZE") {
            cfg.resolution = Some(parse_size(&v, "FRAME_SIZE")?);
        }
        if let Some(v) = get("FRAME_FACE_FOCUS") {
            cfg.face_focus = parse_bool(&v);
        }
        if let Some(v) = get("FRAME_ALBUMS") {
            cfg.albums = split_csv(&v);
        }
        if let Some(v) = get("FRAME_PEOPLE") {
            cfg.people = split_csv(&v);
        }
        if let Some(v) = get("FRAME_SOURCE") {
            let v = v.trim().to_ascii_lowercase();
            if matches!(v.as_str(), "favorites" | "memories" | "all") {
                cfg.source = v;
            } else {
                return Err(format!("FRAME_SOURCE must be favorites|memories|all, got {v:?}"));
            }
        }
        if let Some(v) = get("FRAME_FAVORITES_ONLY") {
            cfg.favorites_only = parse_bool(&v);
        }
        if let Some(v) = get("FRAME_METADATA") {
            cfg.show_meta = parse_bool(&v);
        }
        if let Some(v) = get("WEATHER_LAT") {
            cfg.weather_lat = v.trim().parse().ok();
        }
        if let Some(v) = get("WEATHER_LON") {
            cfg.weather_lon = v.trim().parse().ok();
        }
        if let Some(v) = get("FRAME_WEATHER") {
            cfg.show_weather = parse_bool(&v);
        }
        if let Some(v) = get("FRAME_PROGRESS_BAR") {
            cfg.show_progress = parse_bool(&v);
        }
        if let Some(v) = get("FRAME_GPU") {
            cfg.gpu = parse_bool(&v);
        }
        if let Some(v) = get("FRAME_HEADLESS") {
            cfg.headless = parse_bool(&v);
        }
        if let Some(v) = get("FRAME_VIDEO") {
            cfg.video_enabled = parse_bool(&v);
        }
        if let Some(v) = get("FRAME_GST") {
            if !v.trim().is_empty() {
                cfg.gst_launch = v.trim().to_string();
            }
        }
        if let Some(v) = get("FRAME_CLIP_TMP") {
            if !v.trim().is_empty() {
                cfg.clip_tmp = v.trim().to_string();
            }
        }
        if let Some(v) = get("FRAME_REFRESH") {
            cfg.refresh_secs = parse_u64(&v, "FRAME_REFRESH")?;
        }
        if let Some(v) = get("FRAME_TEST_PATTERN") {
            cfg.test_pattern = parse_bool(&v);
        }
        if let Some(v) = get("FRAME_LAYOUT") {
            let v = v.trim().to_ascii_lowercase();
            if matches!(
                v.as_str(),
                "single" | "splitview" | "portrait" | "landscape"
            ) {
                cfg.layout = v;
            } else {
                return Err(format!("FRAME_LAYOUT must be single|splitview|portrait|landscape, got {v:?}"));
            }
        }
        if let Some(v) = get("FRAME_IMAGE_FIT") {
            let v = v.trim().to_ascii_lowercase();
            if v == "contain" || v == "cover" {
                cfg.image_fit = v;
            } else {
                return Err(format!("FRAME_IMAGE_FIT must be contain|cover, got {v:?}"));
            }
        }
        if let Some(v) = get("FRAME_BACKGROUND_BLUR") {
            cfg.background_blur = parse_bool(&v);
        }

        Ok(cfg)
    }

    /// Convenience for tests / programmatic use.
    pub fn from_map(map: &HashMap<String, String>) -> Result<Config, String> {
        Self::from_getter(|k| map.get(k).cloned())
    }
}

fn split_csv(s: &str) -> Vec<String> {
    s.split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

fn parse_u64(s: &str, name: &str) -> Result<u64, String> {
    s.trim()
        .parse::<u64>()
        .map_err(|_| format!("{name} must be a non-negative integer, got {s:?}"))
}

fn parse_f32(s: &str, name: &str) -> Result<f32, String> {
    let v = s
        .trim()
        .parse::<f32>()
        .map_err(|_| format!("{name} must be a number, got {s:?}"))?;
    if v.is_nan() || v < 0.0 {
        return Err(format!("{name} must be >= 0, got {s:?}"));
    }
    Ok(v)
}

/// Accepts `HH:MM` (also tolerates `H:MM`).
pub fn parse_hhmm(s: &str, name: &str) -> Result<(u8, u8), String> {
    let s = s.trim();
    let (h, m) = s
        .split_once(':')
        .ok_or_else(|| format!("{name} must be HH:MM, got {s:?}"))?;
    let h: u8 = h
        .trim()
        .parse()
        .map_err(|_| format!("{name} hour invalid in {s:?}"))?;
    let m: u8 = m
        .trim()
        .parse()
        .map_err(|_| format!("{name} minute invalid in {s:?}"))?;
    if h > 23 || m > 59 {
        return Err(format!("{name} out of range in {s:?}"));
    }
    Ok((h, m))
}

/// Accepts `WxH`, `W*H`, or `W,H`.
pub fn parse_size(s: &str, name: &str) -> Result<(u32, u32), String> {
    let s = s.trim().to_ascii_lowercase();
    let sep = s.find(['x', '*', ',']);
    let (w, h) = match sep {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => return Err(format!("{name} must be WxH, got {s:?}")),
    };
    let w: u32 = w
        .trim()
        .parse()
        .map_err(|_| format!("{name} width invalid in {s:?}"))?;
    let h: u32 = h
        .trim()
        .parse()
        .map_err(|_| format!("{name} height invalid in {s:?}"))?;
    if w == 0 || h == 0 {
        return Err(format!("{name} dimensions must be > 0"));
    }
    Ok((w, h))
}

pub fn parse_bool(s: &str) -> bool {
    !matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "no" | "off" | ""
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> HashMap<String, String> {
        let mut m = HashMap::new();
        m.insert("IMMICH_URL".into(), "http://10.0.0.2:2283/".into());
        m.insert("IMMICH_API_KEY".into(), "aaa, bbb".into());
        m
    }

    #[test]
    fn defaults_and_trim() {
        let cfg = Config::from_map(&base()).unwrap();
        assert_eq!(cfg.immich_url, "http://10.0.0.2:2283");
        assert_eq!(cfg.api_keys, vec!["aaa", "bbb"]);
        assert_eq!(cfg.interval_secs, 60);
        assert_eq!(cfg.fade_secs, 0.0);
        assert!(cfg.face_focus);
        assert!(cfg.resolution.is_none());
        assert!(!cfg.headless);
    }

    #[test]
    fn full_parse() {
        let mut m = base();
        m.insert("FRAME_INTERVAL".into(), "30".into());
        m.insert("FRAME_FADE".into(), "1.5".into());
        m.insert("FRAME_OFF".into(), "22:00".into());
        m.insert("FRAME_ON".into(), "8:00".into());
        m.insert("FRAME_SIZE".into(), "1024x600".into());
        m.insert("FRAME_FACE_FOCUS".into(), "0".into());
        m.insert("FRAME_ALBUMS".into(), "a1,a2".into());
        m.insert("FRAME_HEADLESS".into(), "1".into());
        let cfg = Config::from_map(&m).unwrap();
        assert_eq!(cfg.interval_secs, 30);
        assert_eq!(cfg.fade_secs, 1.5);
        assert_eq!(cfg.off, Some((22, 0)));
        assert_eq!(cfg.on, Some((8, 0)));
        assert_eq!(cfg.resolution, Some((1024, 600)));
        assert!(!cfg.face_focus);
        assert_eq!(cfg.albums, vec!["a1", "a2"]);
        assert!(cfg.headless);
    }

    #[test]
    fn missing_required() {
        let mut m = HashMap::new();
        m.insert("IMMICH_URL".into(), "http://x".into());
        assert!(Config::from_map(&m).is_err());
    }

    #[test]
    fn bad_values() {
        let mut m = base();
        m.insert("FRAME_OFF".into(), "25:00".into());
        assert!(Config::from_map(&m).is_err());

        let mut m = base();
        m.insert("FRAME_SIZE".into(), "1024".into());
        assert!(Config::from_map(&m).is_err());

        let mut m = base();
        m.insert("FRAME_INTERVAL".into(), "-1".into());
        assert!(Config::from_map(&m).is_err());
    }

    #[test]
    fn size_separators() {
        assert_eq!(parse_size("800x480", "x").unwrap(), (800, 480));
        assert_eq!(parse_size("800*480", "x").unwrap(), (800, 480));
        assert_eq!(parse_size("800,480", "x").unwrap(), (800, 480));
    }

    #[test]
    fn bool_values() {
        for t in ["1", "true", "yes", "on"] {
            assert!(parse_bool(t));
        }
        for f in ["0", "false", "no", "off", ""] {
            assert!(!parse_bool(f));
        }
    }
}
