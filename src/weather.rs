//! Best-effort current-weather overlay via Open-Meteo (no API key needed).
//! Requires a TLS-capable build (`--features https`); failures are silent.

use std::time::{Duration, Instant};

use crate::transport::Endpoint;

pub struct Weather {
    endpoint: Endpoint,
    cache: Option<(String, Instant)>,
    max_age: Duration,
}

impl Weather {
    pub fn new(lat: f64, lon: f64) -> Option<Weather> {
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m"
        );
        let endpoint = Endpoint::parse(&url).ok()?;
        Some(Weather {
            endpoint,
            cache: None,
            max_age: Duration::from_secs(900),
        })
    }

    pub fn text(&mut self) -> Option<String> {
        if let Some((t, at)) = &self.cache {
            if at.elapsed() < self.max_age {
                return Some(t.clone());
            }
        }
        let resp = match self.endpoint.request("GET", "", None, None) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("weather: fetch failed: {e}");
                return None;
            }
        };
        if !(200..300).contains(&resp.status) {
            eprintln!("weather: HTTP {}", resp.status);
            return None;
        }
        let v: serde_json::Value = match serde_json::from_slice(&resp.body) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("weather: decode failed: {e}");
                return None;
            }
        };
        let temp = v.get("current")?.get("temperature_2m")?.as_f64()?;
        let text = format!("{temp:.0}C");
        eprintln!("weather: {text}");
        self.cache = Some((text.clone(), Instant::now()));
        Some(text)
    }
}
