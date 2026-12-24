//! Runs the HTTP side away from the audio path.
//!
//! The service runs at a raised priority for the sake of the audio. Web
//! requests get one thread of their own at a lowered priority, so loading the
//! control page can't take CPU time from Bluetooth decoding or the AirPlay
//! sender. Programs a request starts (avahi-browse) inherit that priority.

use axum::{
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use std::{
    future::Future,
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    sync::LazyLock,
};
use tokio::sync::oneshot;

/// Below everything in the audio path (bluealsa runs at 0, our own audio
/// threads at the service's Nice=-10), but not so low that the page stalls.
#[cfg(target_os = "linux")]
const WEB_NICE: libc::c_int = 10;

#[cfg(target_os = "linux")]
fn lower_priority() {
    // On Linux this applies to the calling thread, not the whole process.
    if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, WEB_NICE) } != 0 {
        tracing::warn!("Couldn't lower the web server's priority: {}", std::io::Error::last_os_error());
    }
}

#[cfg(not(target_os = "linux"))]
fn lower_priority() {}

/// Serve `app` on its own thread until `shutdown` resolves.
pub async fn serve(
    listener: std::net::TcpListener,
    app: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    listener.set_nonblocking(true)?;
    let (done_tx, done_rx) = oneshot::channel();
    std::thread::Builder::new().name("web".into()).spawn(move || {
        lower_priority();
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .and_then(|rt| {
                rt.block_on(async move {
                    let listener = tokio::net::TcpListener::from_std(listener)?;
                    axum::serve(listener, app).with_graceful_shutdown(shutdown).await
                })
            });
        let _ = done_tx.send(result);
    })?;
    done_rx.await.unwrap_or_else(|_| Err(std::io::Error::other("web server thread stopped")))
}

const PAGE: &str = include_str!("control.html");

/// The control page, compressed once.
static PAGE_GZIP: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(PAGE.as_bytes()).and_then(|()| gz.finish()).expect("writing to memory")
});

static PAGE_ETAG: LazyLock<String> = LazyLock::new(|| {
    let mut hasher = DefaultHasher::new();
    PAGE.hash(&mut hasher);
    format!("W/\"{:016x}\"", hasher.finish())
});

/// Control page. A reload of an unchanged page is answered with an empty 304.
pub async fn control_page(headers: HeaderMap) -> Response {
    let has = |name, value: &str| {
        headers.get(name).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains(value))
    };
    let common = [
        (header::ETAG, PAGE_ETAG.as_str()),
        (header::CACHE_CONTROL, "no-cache"),
        (header::VARY, "Accept-Encoding"),
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
    ];
    if has(header::IF_NONE_MATCH, &PAGE_ETAG) {
        (StatusCode::NOT_MODIFIED, common).into_response()
    } else if has(header::ACCEPT_ENCODING, "gzip") {
        (common, [(header::CONTENT_ENCODING, "gzip")], PAGE_GZIP.as_slice()).into_response()
    } else {
        (common, PAGE).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    async fn get(name: header::HeaderName, value: &str) -> (StatusCode, HeaderMap, usize) {
        let mut h = HeaderMap::new();
        h.insert(name, HeaderValue::from_str(value).unwrap());
        let res = control_page(h).await;
        let (parts, body) = res.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        (parts.status, parts.headers, body.len())
    }

    #[tokio::test]
    async fn page_is_compressed_and_revalidated() {
        let (status, headers, plain) = get(header::ACCEPT_ENCODING, "identity").await;
        assert_eq!((status, plain), (StatusCode::OK, PAGE.len()));
        assert!(!headers.contains_key(header::CONTENT_ENCODING));

        let (status, headers, small) = get(header::ACCEPT_ENCODING, "gzip, deflate").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_ENCODING], "gzip");
        assert!(small * 3 < plain, "{small} vs {plain}");

        let etag = headers[header::ETAG].to_str().unwrap().to_owned();
        let (status, _, len) = get(header::IF_NONE_MATCH, &etag).await;
        assert_eq!((status, len), (StatusCode::NOT_MODIFIED, 0));
    }

    #[tokio::test]
    async fn serves_from_its_own_thread_until_shutdown() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let app = Router::new().route(
            "/",
            axum::routing::get(|| async { std::thread::current().name().unwrap_or("").to_owned() }),
        );
        let server = tokio::spawn(serve(listener, app, async { stopped.await.unwrap_or(()) }));

        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut conn = tokio::net::TcpStream::connect(addr).await.unwrap();
        conn.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").await.unwrap();
        let mut reply = String::new();
        conn.read_to_string(&mut reply).await.unwrap();
        assert!(reply.ends_with("web"), "{reply}");

        stop.send(()).unwrap();
        server.await.unwrap().unwrap();
    }
}
