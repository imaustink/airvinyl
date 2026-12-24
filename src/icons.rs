//! Browser tab, home screen and web app icons, embedded in the binary.
//! The sources and usage notes are in `assets/logo/`.

use axum::{http::header, response::IntoResponse, routing::get, Router};

macro_rules! logo {
    ($file:literal) => {
        include_bytes!(concat!("../assets/logo/", $file)).as_slice()
    };
}

const MANIFEST: &str = r##"{
  "name": "airvinyl",
  "short_name": "airvinyl",
  "description": "Bluetooth to AirPlay",
  "start_url": "/",
  "display": "standalone",
  "background_color": "#141312",
  "theme_color": "#141312",
  "icons": [
    {"src": "/icon-192.png", "sizes": "192x192", "type": "image/png"},
    {"src": "/icon-512.png", "sizes": "512x512", "type": "image/png"},
    {"src": "/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable"}
  ]
}"##;

/// (path, content type, body)
const FILES: [(&str, &str, &[u8]); 7] = [
    ("/favicon.svg", "image/svg+xml", logo!("airvinyl-small.svg")),
    ("/favicon.ico", "image/x-icon", logo!("favicon.ico")),
    ("/apple-touch-icon.png", "image/png", logo!("apple-touch-icon.png")),
    ("/icon-192.png", "image/png", logo!("icon-192.png")),
    ("/icon-512.png", "image/png", logo!("icon-512.png")),
    ("/icon-maskable-512.png", "image/png", logo!("icon-maskable-512.png")),
    ("/manifest.webmanifest", "application/manifest+json", MANIFEST.as_bytes()),
];

async fn serve(content_type: &'static str, body: &'static [u8]) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        body,
    )
}

pub fn router() -> Router {
    FILES.into_iter().fold(Router::new(), |router, (path, content_type, body)| {
        router.route(path, get(move || serve(content_type, body)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_the_page_and_manifest_link_to_is_served() {
        let served = |path: &str| FILES.iter().any(|(p, _, _)| *p == path);
        let page = include_str!("control.html");
        for path in ["/favicon.svg", "/favicon.ico", "/apple-touch-icon.png", "/manifest.webmanifest"] {
            assert!(page.contains(&format!("href=\"{path}\"")), "{path} not linked");
            assert!(served(path), "{path} not served");
        }
        let manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
        for icon in manifest["icons"].as_array().unwrap() {
            assert!(served(icon["src"].as_str().unwrap()));
        }
    }

    #[test]
    fn files_match_their_types() {
        for (path, content_type, body) in FILES {
            if content_type == "image/png" {
                assert!(body.starts_with(b"\x89PNG"), "{path}");
            }
        }
    }
}
