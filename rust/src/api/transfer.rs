//! LAN file sharing entry points.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::api::model::{
    TransferAdd, TransferDirection, TransferEvent, TransferInfo, TransferKind,
};
use crate::frb_generated::StreamSink;
use crate::transfer::{self, server, Transfer};

/// The share that is running.
struct Running {
    share: Arc<Transfer>,
    /// What phones open; kept for `transfer_info`.
    url: String,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

static RUNNING: LazyLock<Mutex<Option<Running>>> = LazyLock::new(|| Mutex::new(None));

fn info_of(running: &Running) -> TransferInfo {
    TransferInfo {
        url: running.url.clone(),
        receive_dir: running.share.receive_dir().to_string_lossy().into_owned(),
        files: running.share.files(),
    }
}

/// Starts sharing `files` from this machine. `host` is its address on the LAN
/// to serve on, and `receive_dir` where what the others send is saved. The
/// port is picked by the system, and a secret in every link admits only who
/// the link was shown to. A share already running is replaced.
pub async fn transfer_start(
    host: String,
    receive_dir: String,
    files: Vec<String>,
) -> Result<TransferInfo, String> {
    let addr: SocketAddr = format!("{host}:0")
        .parse()
        .map_err(|_| "本机没有可用的局域网地址".to_owned())?;
    std::fs::create_dir_all(&receive_dir).map_err(|e| format!("建不了接收文件夹：{e}"))?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("无法在 {host} 上开启互传：{e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let mut running = RUNNING.lock().await;
    let previous = running.take();
    let share = Arc::new(Transfer::new(
        transfer::new_token(),
        PathBuf::from(&receive_dir),
    ));
    share.add(files);
    let url = format!("http://{host}:{port}/s/{}", share.token);
    let shutdown = CancellationToken::new();
    let served = server::serve(listener, Arc::clone(&share), shutdown.clone());
    let gone = shutdown.clone();
    let task = tokio::spawn(async move {
        if served.await.is_err() && !gone.is_cancelled() {
            // The listener gave up (the network went away, say): an event
            // with no name tells the UI the share is over.
            transfer::report(TransferDirection::Send, TransferKind::Failed, "", 0, 0);
        }
    });
    let current = Running {
        share,
        url,
        shutdown,
        task,
    };
    let info = info_of(&current);
    *running = Some(current);
    drop(running);
    if let Some(previous) = previous {
        stop(previous).await;
    }
    Ok(info)
}

async fn stop(mut running: Running) {
    running.shutdown.cancel();
    // Graceful, but not for long: a phone holding the page open keeps its
    // connection, and the share was asked to end.
    if tokio::time::timeout(Duration::from_secs(2), &mut running.task)
        .await
        .is_err()
    {
        running.task.abort();
    }
}

/// Ends the share: its link stops working at once.
pub async fn transfer_stop() {
    let running = RUNNING.lock().await.take();
    if let Some(running) = running {
        stop(running).await;
    }
}

/// The share that is running, if any.
pub async fn transfer_info() -> Option<TransferInfo> {
    RUNNING.lock().await.as_ref().map(info_of)
}

/// Offers more files while sharing.
pub async fn transfer_add(files: Vec<String>) -> Result<TransferAdd, String> {
    let running = RUNNING.lock().await;
    let Some(running) = running.as_ref() else {
        return Err("互传没有开启".to_owned());
    };
    let (added, rejected) = running.share.add(files);
    Ok(TransferAdd { added, rejected })
}

/// Stops offering one file. `false` when it was not offered.
pub async fn transfer_remove(id: u32) -> bool {
    RUNNING
        .lock()
        .await
        .as_ref()
        .is_some_and(|r| r.share.remove(id))
}

/// Changes where uploads are saved while sharing.
pub async fn transfer_set_receive_dir(path: String) -> Result<(), String> {
    std::fs::create_dir_all(&path).map_err(|e| format!("建不了接收文件夹：{e}"))?;
    let running = RUNNING.lock().await;
    let Some(running) = running.as_ref() else {
        return Err("互传没有开启".to_owned());
    };
    *running.share.receive_dir.lock().unwrap() = PathBuf::from(&path);
    Ok(())
}

/// Leaves a piece of text for the other side to read and copy on its page.
/// `false` when it repeated the piece just before it, which changes nothing.
pub async fn transfer_add_text(text: String) -> Result<bool, String> {
    let running = RUNNING.lock().await;
    let Some(running) = running.as_ref() else {
        return Err("互传没有开启".to_owned());
    };
    running.share.add_text(text)
}

/// The pieces of text the other side sent, oldest first, while sharing.
pub async fn transfer_texts() -> Vec<String> {
    RUNNING
        .lock()
        .await
        .as_ref()
        .map(|running| running.share.texts())
        .unwrap_or_default()
}

/// What moves, as it moves, for as long as Dart listens.
pub async fn transfer_events(sink: StreamSink<TransferEvent>) {
    let mut events = transfer::events().subscribe();
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            // A slow listener skips rather than drowns.
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => break,
        };
        if sink.add(event).is_err() {
            break;
        }
    }
}

/// Starts the file manager on `path`.
#[cfg(windows)]
fn open_in_file_manager(path: &str) -> std::io::Result<std::process::Child> {
    std::process::Command::new("explorer.exe").arg(path).spawn()
}

/// Starts the file manager on `path`.
#[cfg(not(windows))]
fn open_in_file_manager(path: &str) -> std::io::Result<std::process::Child> {
    std::process::Command::new("xdg-open").arg(path).spawn()
}

/// Shows a folder in the file manager.
pub fn reveal_folder(path: String) -> Result<(), String> {
    if !Path::new(&path).is_dir() {
        return Err("文件夹不存在".to_owned());
    }
    open_in_file_manager(&path)
        .map(|_| ())
        .map_err(|e| format!("打不开文件夹：{e}"))
}
