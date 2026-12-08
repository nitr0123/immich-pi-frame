//! Minimal Immich API client over the local `transport` (HTTP always, HTTPS
//! with `--features https`). No ureq/rustls-ring, so it stays ARMv6-clean.

use serde::Deserialize;

use crate::transport::{Endpoint, Response};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    #[serde(rename = "type", default)]
    pub asset_type: String,
    #[serde(default)]
    pub original_file_name: String,
    #[serde(default)]
    pub file_created_at: String,
    #[serde(default)]
    pub local_date_time: Option<String>,
    #[serde(default)]
    pub live_photo_video_id: Option<String>,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub exif_info: Option<ExifInfo>,
    #[serde(default)]
    pub people: Option<Vec<Person>>,
}

impl Asset {
    pub fn is_live_photo(&self) -> bool {
        self.live_photo_video_id.is_some()
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExifInfo {
    #[serde(default)]
    pub date_time_original: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub birth_date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    assets: Option<SearchAssets>,
}

#[derive(Debug, Deserialize)]
struct SearchAssets {
    #[serde(default)]
    items: Vec<Asset>,
}

#[derive(Debug, Deserialize, Default)]
struct Memory {
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchOptions {
    pub is_favorite: bool,
    pub album_ids: Vec<String>,
    pub person_ids: Vec<String>,
}

const PAGE_SIZE: usize = 1000;
const MAX_PAGES: u32 = 50;

pub struct Client {
    endpoint: Endpoint,
    key: String,
}

impl Client {
    pub fn new(base: &str, key: &str) -> Result<Client> {
        let endpoint = Endpoint::parse(base)?;
        Ok(Client {
            endpoint,
            key: key.to_string(),
        })
    }

    fn expect_ok(resp: Response, ctx: &str) -> Result<Vec<u8>> {
        if (200..300).contains(&resp.status) {
            Ok(resp.body)
        } else {
            Err(format!("{ctx}: HTTP {}", resp.status).into())
        }
    }

    pub fn search_all(&self, opts: &SearchOptions) -> Result<Vec<Asset>> {
        let mut out = Vec::new();
        let mut page = 1u32;
        loop {
            let mut body = serde_json::json!({ "page": page, "size": PAGE_SIZE });
            if opts.is_favorite {
                body["isFavorite"] = serde_json::json!(true);
            }
            if !opts.album_ids.is_empty() {
                body["albumIds"] = serde_json::json!(opts.album_ids);
            }
            if !opts.person_ids.is_empty() {
                body["personIds"] = serde_json::json!(opts.person_ids);
            }
            let raw = serde_json::to_vec(&body)?;
            let resp = self
                .endpoint
                .request(
                    "POST",
                    "/api/search/metadata",
                    Some(&self.key),
                    Some(("application/json", &raw)),
                )
                .map_err(|e| format!("search page {page}: {e}"))?;
            let raw = Self::expect_ok(resp, &format!("search page {page}"))?;
            let parsed: SearchResponse =
                serde_json::from_slice(&raw).map_err(|e| format!("search decode: {e}"))?;
            let items = parsed.assets.map(|a| a.items).unwrap_or_default();
            let n = items.len();
            out.extend(items);
            if n < PAGE_SIZE || page >= MAX_PAGES {
                break;
            }
            page += 1;
        }
        Ok(out)
    }

    /// "On this day" style memories (Kiosk/Frame `memories` source).
    pub fn memories(&self) -> Result<Vec<Asset>> {
        let resp = self
            .endpoint
            .request("GET", "/api/memories", Some(&self.key), None)
            .map_err(|e| format!("memories: {e}"))?;
        let raw = Self::expect_ok(resp, "memories")?;
        let mems: Vec<Memory> =
            serde_json::from_slice(&raw).map_err(|e| format!("memories decode: {e}"))?;
        let mut out = Vec::new();
        for m in mems {
            out.extend(m.assets);
        }
        Ok(out)
    }

    pub fn thumbnail(&self, id: &str, size: &str) -> Result<Vec<u8>> {
        let path = format!("/api/assets/{id}/thumbnail?size={size}");
        let resp = self
            .endpoint
            .request("GET", &path, Some(&self.key), None)
            .map_err(|e| format!("thumbnail {id}: {e}"))?;
        Self::expect_ok(resp, &format!("thumbnail {id}"))
    }

    /// Transcoded H.264 stream for a video asset or a Live Photo's motion part.
    pub fn video_playback(&self, id: &str) -> Result<Vec<u8>> {
        let path = format!("/api/assets/{id}/video/playback");
        let resp = self
            .endpoint
            .request("GET", &path, Some(&self.key), None)
            .map_err(|e| format!("video {id}: {e}"))?;
        Self::expect_ok(resp, &format!("video {id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_asset_json() {
        let json = r#"{
            "assets": { "items": [
                {
                    "id": "abc",
                    "type": "IMAGE",
                    "originalFileName": "IMG_1.HEIC",
                    "fileCreatedAt": "2020-01-02T03:04:05Z",
                    "livePhotoVideoId": "vid-1",
                    "isFavorite": true,
                    "exifInfo": {"city": "Berlin", "country": "Germany", "dateTimeOriginal": "2020-01-02T03:04:05Z"},
                    "people": [{"name": "Ada"}]
                }
            ]}
        }"#;
        let parsed: SearchResponse = serde_json::from_str(json).unwrap();
        let items = parsed.assets.unwrap().items;
        let a = &items[0];
        assert_eq!(a.id, "abc");
        assert!(a.is_live_photo());
        assert_eq!(a.exif_info.as_ref().unwrap().city.as_deref(), Some("Berlin"));
        assert_eq!(a.people.as_ref().unwrap()[0].name.as_deref(), Some("Ada"));
    }

    #[test]
    fn parses_memories_json() {
        let json = r#"[
            {"id":"m1","assets":[{"id":"a1"},{"id":"a2"}]},
            {"id":"m2","assets":[{"id":"a3"}]}
        ]"#;
        let mems: Vec<Memory> = serde_json::from_str(json).unwrap();
        let n: usize = mems.iter().map(|m| m.assets.len()).sum();
        assert_eq!(n, 3);
    }

    #[test]
    fn tolerates_missing_fields() {
        let parsed: SearchResponse =
            serde_json::from_str(r#"{"assets":{"items":[{"id":"x"}]}}"#).unwrap();
        let a = &parsed.assets.unwrap().items[0];
        assert_eq!(a.id, "x");
        assert!(!a.is_live_photo());
    }

    #[test]
    fn client_parses_http_and_https() {
        assert!(Client::new("http://10.0.0.2:2283", "k").is_ok());
        assert!(Client::new("nope", "k").is_err());
    }
}
