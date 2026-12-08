use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use immich_pi_frame::config::{self, Config};
use immich_pi_frame::display::{Display, NullDisplay};
use immich_pi_frame::immich::{Asset, Client, Result as ApiResult, SearchOptions};
use immich_pi_frame::kms::KmsDisplay;
use immich_pi_frame::pool::{self, Item, Pool};
use immich_pi_frame::rng::Rng;
use immich_pi_frame::weather::Weather;
use immich_pi_frame::{image, overlay, time, touch, video};

enum Nav {
    Next,
    Prev,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("fatal: {e}");
        std::process::exit(1);
    }
}

fn env_bool(key: &str) -> bool {
    std::env::var(key)
        .map(|v| config::parse_bool(&v))
        .unwrap_or(false)
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = Config::from_env()?;
    eprintln!(
        "immich-pi-frame: url={} keys={} interval={}s layout={} fit={} blur={} headless={}",
        cfg.immich_url,
        cfg.api_keys.len(),
        cfg.interval_secs,
        cfg.layout,
        cfg.image_fit,
        cfg.background_blur,
        cfg.headless
    );

    let mut display: Box<dyn Display> = if cfg.headless {
        let (w, h) = cfg.resolution.unwrap_or((1024, 600));
        Box::new(NullDisplay::new(w, h))
    } else {
        match KmsDisplay::open(cfg.resolution) {
            Ok(d) => {
                let (w, h) = d.size();
                eprintln!("KMS display: {w}x{h}");
                Box::new(d)
            }
            Err(e) => {
                eprintln!("KMS open failed ({e}); falling back to headless");
                let (w, h) = cfg.resolution.unwrap_or((1024, 600));
                Box::new(NullDisplay::new(w, h))
            }
        }
    };
    let (width, height) = display.size();

    let (touch_tx, touch_rx) = mpsc::channel();
    let touch_on = std::env::var("FRAME_TOUCH")
        .map(|v| config::parse_bool(&v))
        .unwrap_or(true);
    if touch_on {
        let opts = touch::TouchOptions {
            device: std::env::var("FRAME_TOUCH_DEVICE").ok(),
            swap_xy: env_bool("FRAME_TOUCH_SWAP_XY"),
            invert_x: env_bool("FRAME_TOUCH_INVERT_X"),
            invert_y: env_bool("FRAME_TOUCH_INVERT_Y"),
        };
        touch::spawn(opts, touch_tx);
    }

    if cfg.test_pattern {
        eprintln!("test-pattern mode: colour bars {width}x{height}");
        loop {
            let mut img = image::test_pattern(width, height);
            draw_clock(&mut img);
            if let Err(e) = display.present(&img) {
                eprintln!("present failed: {e}");
            }
            thread::sleep(Duration::from_secs(2));
        }
    }

    let clients: Vec<Client> = cfg
        .api_keys
        .iter()
        .map(|k| Client::new(&cfg.immich_url, k))
        .collect::<Result<Vec<_>, _>>()?;
    let vcfg = video::VideoConfig::from_config(&cfg);
    let mut weather = if cfg.show_weather {
        match (cfg.weather_lat, cfg.weather_lon) {
            (Some(la), Some(lo)) => Weather::new(la, lo),
            _ => None,
        }
    } else {
        None
    };

    let mut pool = Pool::new(Vec::new(), Rng::from_time());
    let mut loaded = false;
    let mut last_load: Option<Instant> = None;
    let mut pending: Option<Item> = None;
    let mut history: Vec<Item> = Vec::new();
    let mut skip: HashSet<String> = HashSet::new();
    let mut prev_frame: Option<image::Rgb> = None;

    loop {
        let now = time::now_local();
        let now_min = time::minutes_of_day(now.hour, now.minute);
        let night = match (cfg.off, cfg.on) {
            (Some((oh, om)), Some((nh, nm))) => time::in_window(
                now_min,
                time::minutes_of_day(oh, om),
                time::minutes_of_day(nh, nm),
            ),
            _ => false,
        };
        if night {
            display.blank(true)?;
            // A tap wakes it for one slide.
            match touch_rx.recv_timeout(Duration::from_secs(30)) {
                Ok(_) => eprintln!("tap: wake from night"),
                Err(_) => continue,
            }
        } else {
            display.blank(false)?;
        }

        let stale = last_load
            .map(|t| t.elapsed().as_secs() >= cfg.refresh_secs)
            .unwrap_or(false);
        if !loaded || pool.is_empty() || stale {
            match load_pool(&clients, &cfg) {
                Ok(items) => {
                    eprintln!("loaded {} favourite asset(s)", items.len());
                    pool.set_items(items);
                    loaded = true;
                    last_load = Some(Instant::now());
                    pending = None;
                    skip.clear();
                }
                Err(e) => {
                    eprintln!("load failed: {e}");
                    let _ = touch_rx.recv_timeout(Duration::from_secs(15));
                    continue;
                }
            }
        }

        let item = match pending.take() {
            Some(i) => i,
            None => match pool.next() {
                Some(i) => i.clone(),
                None => {
                    let _ = touch_rx.recv_timeout(Duration::from_secs(10));
                    continue;
                }
            },
        };
        let asset = item.asset.clone();
        if skip.contains(&asset.id) {
            thread::sleep(Duration::from_millis(50));
            continue;
        }
        let client = &clients[item.key_idx.min(clients.len().saturating_sub(1))];
        let img = match fetch_decode(client, &asset.id) {
            Some(i) => i,
            None => {
                skip.insert(asset.id.clone());
                skip_wait(&touch_rx, &cfg);
                continue;
            }
        };

        let portrait = img.height > img.width;
        if cfg.layout == "portrait" && !portrait {
            skip_wait(&touch_rx, &cfg);
            continue;
        }
        if cfg.layout == "landscape" && portrait {
            skip_wait(&touch_rx, &cfg);
            continue;
        }

        let mut handled = false;
        if cfg.layout == "splitview" && portrait {
            let paired = take_next(&mut pending, &mut pool).and_then(|it2| {
                let c2 = &clients[it2.key_idx.min(clients.len().saturating_sub(1))];
                match fetch_decode(c2, &it2.asset.id) {
                    Some(i2) if i2.height > i2.width => Some(i2),
                    Some(_) => {
                        pending = Some(it2);
                        None
                    }
                    None => None,
                }
            });
            if let Some(img2) = paired {
                let mut out = image::splitview(&img, &img2, width, height, cfg.background_blur);
                decorate(&mut out, &cfg, None, &mut weather);
                present_seq(&mut *display, &prev_frame, &out, &cfg);
                prev_frame = Some(out.clone());
                push_history(&mut history, &item);
                hold_and_nav(&mut *display, &out, &cfg, &touch_rx, &mut history, &mut pending);
                handled = true;
            }
        }

        if !handled {
            let gpu_ok = cfg.gpu
                && !cfg.headless
                && asset.live_photo_video_id.is_none()
                && asset.asset_type != "VIDEO";
            let mut done = false;
            if gpu_ok {
                let mut bg = image::blurred_bg(&img, width, height);
                let t = time::now_local();
                overlay::draw_clock(&mut bg, t.hour, t.minute);
                if cfg.show_meta {
                    overlay::draw_metadata(&mut bg, &metadata_lines(&asset));
                }
                if let Some(w) = weather.as_mut().and_then(|w| w.text()) {
                    overlay::draw_top_right(&mut bg, &w);
                }
                display.gpu_photo_clear();
                present(&mut *display, &bg);
                match display.gpu_photo(&img) {
                    Ok(true) => {
                        push_history(&mut history, &item);
                        wait_then_nav(&touch_rx, &cfg, &mut history, &mut pending);
                        done = true;
                    }
                    other => eprintln!("gpu: photo fallback {other:?}"),
                }
            }
            if !done {
                let mut out = render_single(&img, &cfg, width, height);
                decorate(&mut out, &cfg, Some(&asset), &mut weather);
                let ok = present_seq(&mut *display, &prev_frame, &out, &cfg);
                prev_frame = Some(out.clone());
                if ok {
                    maybe_play_video(&asset, client, &cfg, &vcfg, &mut *display);
                    // Restore the still after the external player released the display.
                    let _ = display.present(&out);
                }
                push_history(&mut history, &item);
                hold_and_nav(&mut *display, &out, &cfg, &touch_rx, &mut history, &mut pending);
            }
        }
    }
}

fn wait_nav(rx: &Receiver<touch::Tap>, dur: Duration) -> Option<Nav> {
    match rx.recv_timeout(dur) {
        Ok(t) => {
            let nav = if t.x < 0.34 { Nav::Prev } else { Nav::Next };
            eprintln!("tap x={:.2} -> {}", t.x, if t.x < 0.34 { "prev" } else { "next" });
            Some(nav)
        }
        Err(_) => None,
    }
}

fn wait_then_nav(
    rx: &Receiver<touch::Tap>,
    cfg: &Config,
    history: &mut Vec<Item>,
    pending: &mut Option<Item>,
) {
    if let Some(Nav::Prev) = wait_nav(rx, Duration::from_secs(cfg.interval_secs.max(1))) {
        if history.len() >= 2 {
            history.pop();
            if let Some(prev) = history.pop() {
                *pending = Some(prev);
            }
        }
    }
}

fn handle_nav(t: &touch::Tap, history: &mut Vec<Item>, pending: &mut Option<Item>) {
    let prev = t.x < 0.34;
    eprintln!(
        "tap x={:.2} -> {}",
        t.x,
        if prev { "prev" } else { "next" }
    );
    if prev && history.len() >= 2 {
        history.pop();
        if let Some(p) = history.pop() {
            *pending = Some(p);
        }
    }
}

fn present_seq(
    display: &mut dyn Display,
    prev: &Option<image::Rgb>,
    new: &image::Rgb,
    cfg: &Config,
) -> bool {
    if cfg.fade_secs > 0.05 {
        if let Some(p) = prev {
            if p.width == new.width && p.height == new.height {
                return match display.cross_fade(p, new, cfg.fade_secs) {
                    Ok(()) => true,
                    Err(e) => {
                        eprintln!("crossfade failed: {e}");
                        match display.present(new) {
                            Ok(()) => true,
                            Err(e) => {
                                eprintln!("present failed: {e}");
                                false
                            }
                        }
                    }
                };
            }
        }
    }
    match display.present(new) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("present failed: {e}");
            false
        }
    }
}

fn hold_and_nav(
    display: &mut dyn Display,
    base: &image::Rgb,
    cfg: &Config,
    rx: &Receiver<touch::Tap>,
    history: &mut Vec<Item>,
    pending: &mut Option<Item>,
) {
    if !cfg.show_progress {
        wait_then_nav(rx, cfg, history, pending);
        return;
    }
    let dur = Duration::from_secs(cfg.interval_secs.max(1));
    let slices: u32 = 6;
    let slice = dur / slices;
    let mut scratch = base.clone();
    for i in 1..=slices {
        scratch.data.copy_from_slice(&base.data);
        overlay::draw_progress(&mut scratch, i as f32 / slices as f32);
        let _ = display.present(&scratch);
        if let Ok(t) = rx.recv_timeout(slice) {
            handle_nav(&t, history, pending);
            return;
        }
    }
}

fn push_history(history: &mut Vec<Item>, item: &Item) {
    history.push(item.clone());
    if history.len() > 50 {
        history.remove(0);
    }
}

fn skip_wait(rx: &Receiver<touch::Tap>, cfg: &Config) {
    let _ = rx.recv_timeout(Duration::from_secs(cfg.interval_secs.max(1)));
}

fn decorate(out: &mut image::Rgb, cfg: &Config, asset: Option<&Asset>, weather: &mut Option<Weather>) {
    let t = time::now_local();
    overlay::draw_clock(out, t.hour, t.minute);
    if cfg.show_meta {
        if let Some(a) = asset {
            overlay::draw_metadata(out, &metadata_lines(a));
        }
    }
    if let Some(w) = weather.as_mut().and_then(|w| w.text()) {
        overlay::draw_top_right(out, &w);
    }
}

fn metadata_lines(asset: &Asset) -> Vec<String> {
    let mut lines = Vec::new();
    let date = asset
        .exif_info
        .as_ref()
        .and_then(|e| e.date_time_original.clone())
        .or_else(|| {
            if asset.file_created_at.is_empty() {
                None
            } else {
                Some(asset.file_created_at.clone())
            }
        });
    if let Some(d) = date {
        let day: String = d.chars().take(10).collect();
        if day.len() >= 10 {
            lines.push(day);
        }
    }
    if let Some(e) = &asset.exif_info {
        let parts: Vec<String> = [e.city.clone(), e.state.clone(), e.country.clone()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect();
        if !parts.is_empty() {
            lines.push(parts.join(", ").to_uppercase());
        }
    }
    if let Some(ppl) = &asset.people {
        let names: Vec<String> = ppl
            .iter()
            .filter_map(|p| p.name.clone())
            .filter(|s| !s.is_empty())
            .take(6)
            .collect();
        if !names.is_empty() {
            lines.push(names.join(", ").to_uppercase());
        }
    }
    lines
}

fn draw_clock(img: &mut image::Rgb) {
    let t = time::now_local();
    overlay::draw_clock(img, t.hour, t.minute);
}

fn present(display: &mut dyn Display, img: &image::Rgb) -> bool {
    match display.present(img) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("present failed: {e}");
            false
        }
    }
}

fn render_single(img: &image::Rgb, cfg: &Config, w: u32, h: u32) -> image::Rgb {
    if cfg.image_fit == "cover" {
        image::cover_crop_scale(img, w, h, None)
    } else {
        image::contain_on_blur(img, w, h, cfg.background_blur)
    }
}

fn fetch_decode(client: &Client, id: &str) -> Option<image::Rgb> {
    match client.thumbnail(id, "preview") {
        Ok(b) => match image::decode(&b) {
            Ok(i) => Some(i),
            Err(e) => {
                eprintln!("decode failed for {id}: {e}");
                None
            }
        },
        Err(e) => {
            eprintln!("thumbnail failed for {id}: {e}");
            None
        }
    }
}

fn take_next(pending: &mut Option<Item>, pool: &mut Pool) -> Option<Item> {
    pending.take().or_else(|| pool.next().cloned())
}

fn maybe_play_video(
    asset: &Asset,
    client: &Client,
    cfg: &Config,
    vcfg: &video::VideoConfig,
    display: &mut dyn Display,
) {
    if !cfg.video_enabled || cfg.headless {
        return;
    }
    let id = if let Some(v) = asset.live_photo_video_id.clone() {
        Some(v)
    } else if asset.asset_type == "VIDEO" {
        Some(asset.id.clone())
    } else {
        None
    };
    if let Some(vid) = id {
        match client.video_playback(&vid) {
            Ok(clip) => {
                eprintln!("playing video clip ({} bytes)", clip.len());
                if let Err(e) = video::play_clip(&clip, vcfg, display) {
                    eprintln!("video playback failed: {e}");
                }
            }
            Err(e) => eprintln!("video fetch failed for {vid}: {e}"),
        }
    }
}

fn load_pool(clients: &[Client], cfg: &Config) -> ApiResult<Vec<Item>> {
    let opts = SearchOptions {
        is_favorite: cfg.source == "favorites" || (cfg.source == "all" && cfg.favorites_only),
        album_ids: cfg.albums.clone(),
        person_ids: cfg.people.clone(),
    };
    let mut items = Vec::new();
    for (idx, client) in clients.iter().enumerate() {
        let res = if cfg.source == "memories" {
            client.memories()
        } else {
            client.search_all(&opts)
        };
        match res {
            Ok(assets) => {
                let name = cfg.users.get(idx).map(String::as_str).unwrap_or("?");
                let before = items.len();
                for a in assets {
                    items.push(Item {
                        asset: a,
                        key_idx: idx,
                    });
                }
                eprintln!("  key[{idx}] {name}: +{}", items.len() - before);
            }
            Err(e) => eprintln!("  key[{idx}] load failed: {e}"),
        }
    }
    Ok(pool::dedupe(items))
}
