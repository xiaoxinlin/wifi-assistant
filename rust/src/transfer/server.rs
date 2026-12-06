//! The share's web server: the page phones open, the file list, downloads
//! (with `Range`, so video can be scrubbed) and uploads.

use std::io::SeekFrom;
use std::task::ready;

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use serde_json::json;
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;

use super::{page, parse_range, report, ByteRange, Transfer, PROGRESS_STEP};
use crate::api::model::{TransferDirection, TransferKind};

type Shared = Arc<Transfer>;

/// Serves the share until `shutdown` is cancelled.
pub async fn serve(
    listener: tokio::net::TcpListener,
    share: Shared,
    shutdown: CancellationToken,
) -> std::io::Result<()> {
    axum::serve(listener, router(share))
        .with_graceful_shutdown(shutdown.cancelled_owned())
        .await
}

/// Everything lives under `/s/<token>/`: the token in the path is what
/// admits a request.
fn router(share: Shared) -> Router {
    Router::new()
        .route("/s/{token}", get(show_page))
        .route("/s/{token}/api/list", get(list))
        .route("/s/{token}/dl/{id}", get(download).head(download_head))
        // A note is small; the limit that suits uploads does not suit it.
        .route(
            "/s/{token}/api/texts",
            get(texts)
                .post(send_text)
                .layer(DefaultBodyLimit::max(super::TEXT_LIMIT + 1024)),
        )
        .route("/s/{token}/api/upload", post(upload))
        // Uploads are whole files, as large as the sender likes.
        .layer(DefaultBodyLimit::disable())
        .with_state(share)
}

/// The secret in the path must be the share's; anything else is "not here",
/// without saying why.
fn admitted(share: &Transfer, token: &str) -> Result<(), Response> {
    if token == share.token {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND.into_response())
    }
}

fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

fn internal() -> Response {
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

async fn show_page(State(share): State<Shared>, Path(token): Path<String>) -> Response {
    match admitted(&share, &token) {
        Ok(()) => (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            page::PAGE,
        )
            .into_response(),
        Err(refused) => refused,
    }
}

/// What is offered, for the page to list.
async fn list(State(share): State<Shared>, Path(token): Path<String>) -> Response {
    if admitted(&share, &token).is_err() {
        return not_found();
    }
    let files: Vec<_> = share
        .files()
        .into_iter()
        .map(|f| json!({"id": f.id, "name": f.name, "size": f.size}))
        .collect();
    Json(files).into_response()
}

/// The notes this machine left for the page.
async fn texts(State(share): State<Shared>, Path(token): Path<String>) -> Response {
    if admitted(&share, &token).is_err() {
        return not_found();
    }
    Json(json!({ "texts": share.shared_texts() })).into_response()
}

/// Takes a piece of text from the page, as the request body, and reports it.
async fn send_text(
    State(share): State<Shared>,
    Path(token): Path<String>,
    body: Bytes,
) -> Response {
    if admitted(&share, &token).is_err() {
        return not_found();
    }
    let refused =
        |why: &str| (StatusCode::BAD_REQUEST, Json(json!({ "error": why }))).into_response();
    let Ok(text) = std::str::from_utf8(&body) else {
        return refused("文字不是 UTF-8 编码");
    };
    match share.receive_text(text.to_owned()) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(why) => refused(&why),
    }
}

/// A download got as far as streaming: the range is settled and the file is
/// open at the right place.
struct Begun {
    status: StatusCode,
    length: u64,
    /// `Content-Range` when only part of the file goes out.
    range: Option<HeaderValue>,
    name: String,
    /// Reads exactly the bytes to send; `None` for a `HEAD` request.
    reader: Option<Pin<Box<dyn tokio::io::AsyncRead + Send>>>,
}

async fn begin(
    share: &Shared,
    token: &str,
    id: u32,
    headers: &HeaderMap,
    head_only: bool,
) -> Result<Begun, Response> {
    admitted(share, token)?;
    let offered = share
        .files()
        .into_iter()
        .find(|f| f.id == id)
        .ok_or_else(not_found)?;
    let mut file = tokio::fs::File::open(&offered.path)
        .await
        .map_err(|_| not_found())?;
    let total = file.metadata().await.map_err(|_| internal())?.len();
    let asked = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(|text| parse_range(text, total));
    let (length, status, range) = match asked.unwrap_or(ByteRange::Whole) {
        ByteRange::Whole => (total, StatusCode::OK, None),
        ByteRange::Part(start, length) => {
            file.seek(SeekFrom::Start(start))
                .await
                .map_err(|_| internal())?;
            let range = format!("bytes {start}-{}/{total}", start + length - 1);
            (
                length,
                StatusCode::PARTIAL_CONTENT,
                HeaderValue::from_str(&range).ok(),
            )
        }
        ByteRange::Unsatisfiable => {
            let mut refused = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{total}")) {
                refused.headers_mut().insert(header::CONTENT_RANGE, value);
            }
            return Err(refused);
        }
    };
    Ok(Begun {
        status,
        length,
        range,
        name: offered.name,
        reader: (!head_only).then(|| Box::pin(file.take(length)) as _),
    })
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `attachment; filename="…"; filename*=UTF-8''…`: the ASCII name for old
/// clients, the real one for the rest.
fn content_disposition(name: &str) -> HeaderValue {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii() && !c.is_ascii_control() && c != '"' {
                c
            } else {
                '_'
            }
        })
        .collect();
    HeaderValue::from_str(&format!(
        "attachment; filename=\"{ascii}\"; filename*=UTF-8''{}",
        percent_encode(name)
    ))
    .unwrap_or(HeaderValue::from_static("attachment"))
}

fn file_headers(begun: &Begun) -> Vec<(HeaderName, HeaderValue)> {
    let mut headers = vec![
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        ),
        (header::CONTENT_LENGTH, HeaderValue::from(begun.length)),
        (
            header::CONTENT_DISPOSITION,
            content_disposition(&begun.name),
        ),
        (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
    ];
    if let Some(range) = &begun.range {
        headers.push((header::CONTENT_RANGE, range.clone()));
    }
    headers
}

async fn download(
    State(share): State<Shared>,
    Path((token, id)): Path<(String, u32)>,
    headers: HeaderMap,
) -> Response {
    let mut begun = match begin(&share, &token, id, &headers, false).await {
        Ok(begun) => begun,
        Err(refused) => return refused,
    };
    let length = begun.length;
    let name = begun.name.clone();
    report(
        TransferDirection::Send,
        TransferKind::Started,
        &name,
        0,
        length,
    );
    let reader = begun.reader.take().expect("a GET gets a reader");
    let stream = Counted {
        inner: Box::pin(ReaderStream::with_capacity(reader, 128 * 1024)),
        name,
        sent: 0,
        total: length,
        since: 0,
        finished: false,
    };
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = begun.status;
    response.headers_mut().extend(file_headers(&begun));
    response
}

/// Browsers and players ask for the size first; no transfer is reported.
async fn download_head(
    State(share): State<Shared>,
    Path((token, id)): Path<(String, u32)>,
    headers: HeaderMap,
) -> Response {
    match begin(&share, &token, id, &headers, true).await {
        Ok(begun) => {
            let mut response = begun.status.into_response();
            response.headers_mut().extend(file_headers(&begun));
            response
        }
        Err(refused) => refused,
    }
}

/// The download's bytes, counted for the progress reports.
struct Counted {
    inner: Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>,
    name: String,
    sent: u64,
    total: u64,
    /// Bytes moved since the last report.
    since: u64,
    finished: bool,
}

impl Stream for Counted {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        // Nothing here is pinned but the box, which is `Unpin` on its own.
        let this = self.get_mut();
        match ready!(this.inner.as_mut().poll_next(cx)) {
            None => {
                this.finished = true;
                report(
                    TransferDirection::Send,
                    TransferKind::Done,
                    &this.name,
                    this.sent,
                    this.total,
                );
                Poll::Ready(None)
            }
            Some(Ok(bytes)) => {
                let moved = bytes.len() as u64;
                this.sent += moved;
                this.since += moved;
                if this.since >= PROGRESS_STEP {
                    this.since = 0;
                    report(
                        TransferDirection::Send,
                        TransferKind::Progress,
                        &this.name,
                        this.sent,
                        this.total,
                    );
                }
                Poll::Ready(Some(Ok(bytes)))
            }
            Some(Err(error)) => {
                this.finished = true;
                report(
                    TransferDirection::Send,
                    TransferKind::Failed,
                    &this.name,
                    this.sent,
                    this.total,
                );
                Poll::Ready(Some(Err(error)))
            }
        }
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        // The connection is closed without asking for the stream's end once
        // the announced length is written, so this is where a whole download
        // ends well. Anything less means the other end went away mid-file:
        // say so, or the sender's screen would show a transfer in progress
        // forever.
        if !self.finished {
            let whole = self.sent == self.total;
            report(
                TransferDirection::Send,
                if whole {
                    TransferKind::Done
                } else {
                    TransferKind::Failed
                },
                &self.name,
                self.sent,
                self.total,
            );
        }
    }
}

/// Receives the page's uploads, one file per part, into the receive folder,
/// and answers with what was saved. Each part's file name is the sender's,
/// made safe; a taken name gets a number rather than overwriting anything.
///
/// Written as one function on purpose: the part's type has no name that
/// would go into a signature.
async fn upload(
    State(share): State<Shared>,
    Path(token): Path<String>,
    mut multipart: Multipart,
) -> Response {
    if admitted(&share, &token).is_err() {
        return not_found();
    }
    if std::fs::create_dir_all(share.receive_dir()).is_err() {
        return internal();
    }
    let mut saved = Vec::new();
    let mut broken = false;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => {
                broken = true;
                break;
            }
        };
        let dest = share.destination(field.file_name().unwrap_or("file"));
        let name = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Known when the browser says so; the progress goes by what arrived.
        let total = field
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        report(
            TransferDirection::Receive,
            TransferKind::Started,
            &name,
            0,
            total,
        );
        let mut out = match tokio::fs::File::create(&dest).await {
            Ok(file) => tokio::io::BufWriter::new(file),
            Err(error) => {
                saved.push(json!({"error": format!("电脑上建不了文件（{error}）")}));
                continue;
            }
        };
        let mut stream = Box::pin(field);
        let (mut received, mut since) = (0u64, 0u64);
        let failure = loop {
            match stream.next().await {
                None => break None,
                Some(Err(error)) => break Some(format!("上传中断（{error}）")),
                Some(Ok(bytes)) => {
                    if let Err(error) = out.write_all(&bytes).await {
                        break Some(format!("电脑上写不进去（{error}）"));
                    }
                    let moved = bytes.len() as u64;
                    received += moved;
                    since += moved;
                    if since >= PROGRESS_STEP {
                        since = 0;
                        report(
                            TransferDirection::Receive,
                            TransferKind::Progress,
                            &name,
                            received,
                            total,
                        );
                    }
                }
            }
        };
        let sealed = failure.is_none() && out.flush().await.is_ok() && out.shutdown().await.is_ok();
        drop(out);
        if let Some(reason) = failure.filter(|_| !sealed) {
            let _ = tokio::fs::remove_file(&dest).await;
            report(
                TransferDirection::Receive,
                TransferKind::Failed,
                &name,
                received,
                total,
            );
            saved.push(json!({"error": reason}));
            continue;
        }
        report(
            TransferDirection::Receive,
            TransferKind::Done,
            &name,
            received,
            received,
        );
        saved.push(json!({"name": name, "size": received}));
    }
    let mut response = Json(json!({"saved": saved})).into_response();
    if broken && saved.is_empty() {
        *response.status_mut() = StatusCode::BAD_REQUEST;
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::model::TransferEvent;
    use reqwest::header::{
        ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE,
    };

    /// A share on this machine with one file of 1000 bytes offered, and the
    /// address its page lives at.
    async fn share(
        tag: &str,
    ) -> (
        String,
        Arc<Transfer>,
        CancellationToken,
        tokio::task::JoinHandle<()>,
    ) {
        let dir =
            std::env::temp_dir().join(format!("wifi-assistant-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("offered")).unwrap();
        let content: Vec<u8> = (0..1000u32).map(|i| i as u8).collect();
        let offered = dir.join("offered").join("a.bin");
        std::fs::write(&offered, &content).unwrap();

        let transfer = Arc::new(Transfer::new("secret".to_owned(), dir.join("received")));
        transfer.add(vec![offered.to_string_lossy().into_owned()]);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn({
            let transfer = Arc::clone(&transfer);
            let shutdown = shutdown.clone();
            async move {
                let _ = serve(listener, transfer, shutdown).await;
            }
        });
        let base = format!("http://{addr}/s/{}", transfer.token);
        (base, transfer, shutdown, task)
    }

    async fn stop(
        share: (
            String,
            Arc<Transfer>,
            CancellationToken,
            tokio::task::JoinHandle<()>,
        ),
    ) {
        share.2.cancel();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), share.3).await;
        let dir = share.1.receive_dir().parent().unwrap().to_path_buf();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn the_page_and_the_list_want_the_secret() {
        let running = share("page").await;
        let (base, ..) = &running;
        let client = crate::tools::httpx::client().unwrap();

        let page = client.get(base).send().await.unwrap();
        assert_eq!(page.status(), 200);
        assert!(page.text().await.unwrap().contains("文件互传"));

        let list: Vec<serde_json::Value> = client
            .get(format!("{base}/api/list"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["name"], "a.bin");
        assert_eq!(list[0]["size"], 1000);

        for path in ["/nope", "/nope/api/list", "/", ""] {
            let refused = client
                .get(format!(
                    "http://{}{path}",
                    base.trim_start_matches("http://")
                        .split('/')
                        .next()
                        .unwrap()
                ))
                .send()
                .await
                .unwrap();
            assert_eq!(refused.status(), 404, "without the secret: {path}");
        }
        stop(running).await;
    }

    #[tokio::test]
    async fn a_file_downloads_whole_or_in_parts() {
        let running = share("download").await;
        let (base, ..) = &running;
        let client = crate::tools::httpx::client().unwrap();
        let content: Vec<u8> = (0..1000u32).map(|i| i as u8).collect();

        let whole = client.get(format!("{base}/dl/1")).send().await.unwrap();
        assert_eq!(whole.status(), 200);
        assert_eq!(whole.headers()[CONTENT_LENGTH], "1000");
        assert_eq!(whole.headers()[ACCEPT_RANGES], "bytes");
        let disposition = whole.headers()[CONTENT_DISPOSITION].to_str().unwrap();
        assert!(disposition.contains("filename=\"a.bin\""), "{disposition}");
        assert_eq!(whole.bytes().await.unwrap(), content);

        let part = client
            .get(format!("{base}/dl/1"))
            .header(RANGE, "bytes=100-199")
            .send()
            .await
            .unwrap();
        assert_eq!(part.status(), 206);
        assert_eq!(part.headers()[CONTENT_RANGE], "bytes 100-199/1000");
        assert_eq!(part.headers()[CONTENT_LENGTH], "100");
        assert_eq!(part.bytes().await.unwrap()[..], content[100..200]);

        let tail = client
            .get(format!("{base}/dl/1"))
            .header(RANGE, "bytes=-10")
            .send()
            .await
            .unwrap();
        assert_eq!(tail.status(), 206);
        assert_eq!(tail.bytes().await.unwrap()[..], content[990..]);

        let beyond = client
            .get(format!("{base}/dl/1"))
            .header(RANGE, "bytes=5000-")
            .send()
            .await
            .unwrap();
        assert_eq!(beyond.status(), 416);

        let head = client.head(format!("{base}/dl/1")).send().await.unwrap();
        assert_eq!(head.status(), 200);
        assert_eq!(head.headers()[CONTENT_LENGTH], "1000");

        let missing = client.get(format!("{base}/dl/99")).send().await.unwrap();
        assert_eq!(missing.status(), 404);
        stop(running).await;
    }

    /// Everything reported since the last call, once nothing more comes for
    /// a moment. Other tests report on the same channel.
    async fn reported(
        events: &mut tokio::sync::broadcast::Receiver<TransferEvent>,
    ) -> Vec<TransferEvent> {
        let mut seen = Vec::new();
        loop {
            match tokio::time::timeout(std::time::Duration::from_millis(400), events.recv()).await {
                Ok(Ok(event)) => seen.push(event),
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
                _ => return seen,
            }
        }
    }

    /// What the events say happened to the file called `name`.
    fn of(seen: &[TransferEvent], name: &str) -> Vec<(TransferKind, u64)> {
        seen.iter()
            .filter(|event| event.name == name)
            .map(|event| (event.kind, event.bytes))
            .collect()
    }

    #[tokio::test]
    async fn a_download_says_whether_it_reached_the_other_end() {
        let running = share("ended").await;
        let (base, transfer, ..) = &running;
        // Offered here under names no other test offers.
        let dir = transfer.receive_dir().parent().unwrap().to_path_buf();
        let empty = dir.join("offered").join("empty.bin");
        let big = dir.join("offered").join("big.bin");
        std::fs::write(&empty, b"").unwrap();
        let size = 24u64 << 20;
        std::fs::write(&big, vec![7u8; size as usize]).unwrap();
        assert!(transfer.remove(1));
        let (added, rejected) = transfer.add(vec![
            empty.to_string_lossy().into_owned(),
            big.to_string_lossy().into_owned(),
        ]);
        assert!(rejected.is_empty());
        let (empty_id, big_id) = (added[0].id, added[1].id);
        let mut events = super::super::events().subscribe();
        let client = crate::tools::httpx::client().unwrap();

        // Whole files and asked-for parts that arrive in full are sends that
        // ended well, not broken-off ones.
        let whole = client
            .get(format!("{base}/dl/{empty_id}"))
            .send()
            .await
            .unwrap();
        assert_eq!(whole.status(), 200);
        assert_eq!(whole.bytes().await.unwrap().len(), 0);
        let part = client
            .get(format!("{base}/dl/{big_id}"))
            .header(RANGE, "bytes=0-999999")
            .send()
            .await
            .unwrap();
        assert_eq!(part.status(), 206);
        assert_eq!(part.bytes().await.unwrap().len(), 1_000_000);

        let seen = reported(&mut events).await;
        assert_eq!(
            of(&seen, "empty.bin"),
            vec![(TransferKind::Started, 0), (TransferKind::Done, 0)]
        );
        let part = of(&seen, "big.bin");
        assert_eq!(part.first(), Some(&(TransferKind::Started, 0)));
        assert_eq!(part.last(), Some(&(TransferKind::Done, 1_000_000)));

        // Someone who hangs up before the file is out broke it off.
        let host = base
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap()
            .to_owned();
        let mut socket = tokio::net::TcpStream::connect(&host).await.unwrap();
        socket
            .write_all(
                format!("GET /s/secret/dl/{big_id} HTTP/1.1\r\nHost: phone\r\n\r\n").as_bytes(),
            )
            .await
            .unwrap();
        let mut first = [0u8; 4096];
        socket.read_exact(&mut first).await.unwrap();
        drop(socket);

        let seen = reported(&mut events).await;
        let (kind, sent) = of(&seen, "big.bin")
            .last()
            .copied()
            .expect("the broken-off send is reported");
        assert_eq!(kind, TransferKind::Failed);
        assert!(sent < size, "not the whole file went out: {sent}");
        stop(running).await;
    }

    #[tokio::test]
    async fn uploads_land_in_the_receive_folder() {
        let running = share("upload").await;
        let (base, transfer, ..) = &running;
        let boundary = "wifi-assistant-boundary";
        let body = format!(
            "--{boundary}\r\n\
             Content-Disposition: form-data; name=\"files\"; filename=\"..\\..\\evil..txt\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n\
             hello upload\r\n\
             --{boundary}\r\n\
             Content-Disposition: form-data; name=\"files\"; filename=\"照片.jpg\"\r\n\r\n\
             not really a picture\r\n\
             --{boundary}--\r\n"
        );
        let client = crate::tools::httpx::client().unwrap();
        let post = || {
            client
                .post(format!("{base}/api/upload"))
                .header(
                    CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(body.clone())
        };

        let saved: serde_json::Value = post().send().await.unwrap().json().await.unwrap();
        let names: Vec<&str> = saved["saved"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["evil..txt", "照片.jpg"], "names are made safe");
        let dir = transfer.receive_dir();
        assert_eq!(
            std::fs::read_to_string(dir.join("evil..txt")).unwrap(),
            "hello upload"
        );
        assert!(dir.join("照片.jpg").is_file());

        // The same files again: nothing is overwritten.
        let saved: serde_json::Value = post().send().await.unwrap().json().await.unwrap();
        let names: Vec<&str> = saved["saved"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["evil. (2).txt", "照片 (2).jpg"]);
        assert_eq!(
            std::fs::read_to_string(dir.join("evil..txt")).unwrap(),
            "hello upload"
        );

        // A well-formed upload to the wrong address: not a word about why.
        let refused = client
            .post(base.replace("secret", "nope") + "/api/upload")
            .header(
                CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(refused.status(), 404);
        stop(running).await;
    }

    #[tokio::test]
    async fn text_goes_both_ways() {
        let running = share("text").await;
        let (base, transfer, ..) = &running;
        let client = crate::tools::httpx::client().unwrap();

        // The other side sends a line; it is kept and reported.
        let sent = client
            .post(format!("{base}/api/texts"))
            .body("验证码 482913")
            .send()
            .await
            .unwrap();
        assert_eq!(sent.status(), 200);
        assert_eq!(transfer.texts(), ["验证码 482913"]);

        let blank = client
            .post(format!("{base}/api/texts"))
            .body("   ")
            .send()
            .await
            .unwrap();
        assert_eq!(blank.status(), 400);

        // The notes this machine leaves show on the page, and nowhere else.
        transfer
            .add_text("https://example.com/a-long-link".to_owned())
            .unwrap();
        transfer.add_text("第二条".to_owned()).unwrap();
        let shown: serde_json::Value = client
            .get(format!("{base}/api/texts"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            shown["texts"],
            serde_json::json!(["https://example.com/a-long-link", "第二条"])
        );

        let refused = client
            .get(base.replace("secret", "nope") + "/api/texts")
            .send()
            .await
            .unwrap();
        assert_eq!(refused.status(), 404);
        stop(running).await;
    }
}
