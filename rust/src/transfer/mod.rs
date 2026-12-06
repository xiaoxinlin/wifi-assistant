//! LAN file sharing: a small web server on this machine that phones and
//! other computers open in a browser to download the offered files and to
//! send their own. Nothing has to be installed on the other side.
//!
//! The link carries a secret, so only someone it was shown to (by QR code or
//! message) reaches the page, and only while the share is on.

pub mod page;
pub mod server;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};

use tokio::sync::broadcast;

use crate::api::model::{TransferDirection, TransferEvent, TransferFile, TransferKind};

/// How much has to move between two progress reports.
pub const PROGRESS_STEP: u64 = 512 * 1024;

/// The longest piece of text that goes either way.
pub const TEXT_LIMIT: usize = 16 * 1024;

/// How many pieces of text from the other side are kept.
pub const TEXT_KEEP: usize = 50;

/// The share that is running: what is offered, where uploads go, and the
/// text that goes both ways.
pub struct Transfer {
    /// The secret in every link.
    pub token: String,
    pub receive_dir: Mutex<PathBuf>,
    files: Mutex<Vec<TransferFile>>,
    next_id: AtomicU32,
    /// What this machine leaves for the page, oldest first.
    shared_texts: Mutex<Vec<String>>,
    /// What the other side sent, oldest first.
    notes: Mutex<Vec<String>>,
}

impl Transfer {
    pub fn new(token: String, receive_dir: PathBuf) -> Self {
        Self {
            token,
            receive_dir: Mutex::new(receive_dir),
            files: Mutex::new(Vec::new()),
            next_id: AtomicU32::new(1),
            shared_texts: Mutex::new(Vec::new()),
            notes: Mutex::new(Vec::new()),
        }
    }

    /// Offers files. Those that cannot be read are named in the second list.
    pub fn add(&self, paths: impl IntoIterator<Item = String>) -> (Vec<TransferFile>, Vec<String>) {
        let mut added = Vec::new();
        let mut rejected = Vec::new();
        for path in paths {
            let path = PathBuf::from(path);
            // Offering the same file twice would only confuse.
            let known = path.to_string_lossy().into_owned();
            if self.files.lock().unwrap().iter().any(|f| f.path == known) {
                continue;
            }
            match describe(&path, &self.next_id) {
                Ok(file) => {
                    self.files.lock().unwrap().push(file.clone());
                    added.push(file);
                }
                Err(reason) => rejected.push(format!("{}：{reason}", path.display())),
            }
        }
        (added, rejected)
    }

    /// Stops offering a file. `false` when it was not offered.
    pub fn remove(&self, id: u32) -> bool {
        let mut files = self.files.lock().unwrap();
        let before = files.len();
        files.retain(|f| f.id != id);
        files.len() != before
    }

    pub fn files(&self) -> Vec<TransferFile> {
        self.files.lock().unwrap().clone()
    }

    /// The folder uploads are saved to.
    pub fn receive_dir(&self) -> PathBuf {
        self.receive_dir.lock().unwrap().clone()
    }

    /// Where an upload named `raw` is to be saved: in the receive folder,
    /// under a name that is safe and not taken.
    pub fn destination(&self, raw: &str) -> PathBuf {
        unique_path(&self.receive_dir(), &sanitize_name(raw))
    }

    /// Leaves `text` for the page to show and copy. `Err` says why it was
    /// not taken.
    pub fn add_text(&self, text: String) -> Result<bool, String> {
        keep(&self.shared_texts, text)
    }

    /// What the page shows, oldest first.
    pub fn shared_texts(&self) -> Vec<String> {
        self.shared_texts.lock().unwrap().clone()
    }

    /// Takes a piece of text the other side sent, and reports it. `Err`
    /// says why it was not taken.
    pub fn receive_text(&self, text: String) -> Result<(), String> {
        if !keep(&self.notes, text)? {
            return Ok(());
        }
        let text = self.notes.lock().unwrap().last().unwrap().clone();
        report_note(&text);
        Ok(())
    }

    /// What the other side sent, oldest first.
    pub fn texts(&self) -> Vec<String> {
        self.notes.lock().unwrap().clone()
    }
}

/// Puts `text` on a list of kept pieces: trimmed, not empty, not too long,
/// and not the same as the one just before it. Only a bounded number of
/// pieces stay on the list. Says whether the piece was added.
fn keep(list: &Mutex<Vec<String>>, text: String) -> Result<bool, String> {
    if text.len() > TEXT_LIMIT {
        return Err(format!("文字太长了，最多 {TEXT_LIMIT} 个字节"));
    }
    let text = text.trim().to_owned();
    if text.is_empty() {
        return Err("没有内容".to_owned());
    }
    let mut list = list.lock().unwrap();
    if list.last().is_some_and(|last| *last == text) {
        // Sending the same line twice in a row is a slip of the thumb.
        return Ok(false);
    }
    list.push(text);
    if list.len() > TEXT_KEEP {
        list.remove(0);
    }
    Ok(true)
}

/// `path` as an offered file, or why it cannot be one.
fn describe(path: &Path, next_id: &AtomicU32) -> Result<TransferFile, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("读不到（{e}）"))?;
    if !meta.is_file() {
        return Err("不是文件".to_owned());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.is_empty() {
        return Err("没有文件名".to_owned());
    }
    Ok(TransferFile {
        id: next_id.fetch_add(1, Ordering::Relaxed),
        path: path.to_string_lossy().into_owned(),
        name,
        size: meta.len(),
    })
}

/// A secret for the links: 16 hex digits.
pub fn new_token() -> String {
    let mut bytes = [0u8; 8];
    getrandom::getrandom(&mut bytes).expect("the system has no random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every share reports what moves on this channel.
pub fn events() -> &'static broadcast::Sender<TransferEvent> {
    static EVENTS: LazyLock<broadcast::Sender<TransferEvent>> =
        LazyLock::new(|| broadcast::Sender::new(256));
    &EVENTS
}

/// Tells whoever listens that a transfer moved.
pub fn report(
    direction: TransferDirection,
    kind: TransferKind,
    name: &str,
    bytes: u64,
    total: u64,
) {
    let _ = events().send(TransferEvent {
        direction,
        kind,
        name: name.to_owned(),
        bytes,
        total,
    });
}

/// Tells whoever listens that the other side sent a piece of text.
pub fn report_note(text: &str) {
    let _ = events().send(TransferEvent {
        direction: TransferDirection::Receive,
        kind: TransferKind::Note,
        name: text.to_owned(),
        bytes: text.len() as u64,
        total: text.len() as u64,
    });
}

/// `raw` with only its file name left, made of characters every file system
/// takes: what a browser sends may carry a path, or characters Windows
/// refuses.
pub fn sanitize_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let mut name: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    name = name.trim_matches('.').trim().to_owned();
    if name.is_empty() || name == ".." {
        name = "file".to_owned();
    }
    name
}

/// Where to save a file called `name` in `dir`: under that name if it is
/// free, else `name (2).ext`, `name (3).ext`, ...
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let direct = dir.join(name);
    if !direct.exists() {
        return direct;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..10_000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(direct)
}

/// What a `Range` header asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteRange {
    /// There is no header, or it is not understood: send everything.
    Whole,
    /// From this offset, this many bytes.
    Part(u64, u64),
    /// Beyond the end of the file.
    Unsatisfiable,
}

/// Reads a `Range: bytes=…` header for a file of `total` bytes. Only the
/// one-range form is understood; anything else sends the whole file.
pub fn parse_range(header: &str, total: u64) -> ByteRange {
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return ByteRange::Whole;
    };
    if spec.contains(',') {
        return ByteRange::Whole;
    }
    let (start, end) = spec.split_once('-').unwrap_or((spec, ""));
    match (start.trim().parse::<u64>(), end.trim().parse::<u64>()) {
        // A range from the end: the last N bytes.
        (Err(_), Ok(tail)) if tail > 0 => {
            if tail >= total {
                ByteRange::Part(0, total)
            } else {
                ByteRange::Part(total - tail, tail)
            }
        }
        (Ok(start), end) => {
            if start >= total {
                return ByteRange::Unsatisfiable;
            }
            let last = match end {
                Ok(end) => end.min(total - 1),
                Err(_) => total - 1,
            };
            if end.is_ok() && last < start {
                return ByteRange::Unsatisfiable;
            }
            ByteRange::Part(start, last - start + 1)
        }
        _ => ByteRange::Whole,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_file_name_is_kept_and_unsafe_characters_go() {
        assert_eq!(sanitize_name("C:\\Users\\me\\照片.jpg"), "照片.jpg");
        assert_eq!(sanitize_name("/sdcard/dcim/a:b?.png"), "a_b_.png");
        assert_eq!(sanitize_name("..\\..\\evil.exe"), "evil.exe");
        assert_eq!(sanitize_name("   "), "file");
        assert_eq!(sanitize_name(".."), "file");
        assert_eq!(sanitize_name("a\u{1}.txt"), "a_.txt");
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir =
            std::env::temp_dir().join(format!("wifi-assistant-test-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        std::fs::write(dir.join("a (2).txt"), b"x").unwrap();

        assert_eq!(
            unique_path(&dir, "a.txt"),
            dir.join("a (3).txt"),
            "the next free number"
        );
        assert_eq!(unique_path(&dir, "b.txt"), dir.join("b.txt"));
        assert_eq!(unique_path(&dir, "b"), dir.join("b"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn offered_files_get_their_own_ids_and_come_once() {
        let dir =
            std::env::temp_dir().join(format!("wifi-assistant-test-offer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.txt");
        std::fs::write(&a, b"hello").unwrap();

        let share = Transfer::new("t".to_owned(), dir.clone());
        let (added, rejected) = share.add(vec![
            a.to_string_lossy().into_owned(),
            a.to_string_lossy().into_owned(),
            dir.join("missing.txt").to_string_lossy().into_owned(),
        ]);

        assert_eq!(added.len(), 1);
        assert_eq!(added[0].name, "a.txt");
        assert_eq!(added[0].size, 5);
        assert_eq!(added[0].id, 1);
        assert_eq!(rejected.len(), 1);
        assert!(rejected[0].contains("missing.txt"));

        assert!(share.remove(1));
        assert!(!share.remove(1));
        assert!(share.files().is_empty());
        let (again, _) = share.add(vec![a.to_string_lossy().into_owned()]);
        assert_eq!(again[0].id, 2, "ids are not reused");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tokens_differ_and_are_hex() {
        let a = new_token();
        let b = new_token();
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn text_goes_both_ways_and_repeats_are_dropped() {
        let share = Transfer::new("t".to_owned(), std::env::temp_dir());
        assert!(share.shared_texts().is_empty());

        share
            .add_text("  https://example.com \n".to_owned())
            .unwrap();
        share.add_text("再来一条".to_owned()).unwrap();
        assert_eq!(share.shared_texts(), ["https://example.com", "再来一条"]);

        share.receive_text("验证码 1234".to_owned()).unwrap();
        share.receive_text("验证码 1234".to_owned()).unwrap();
        share.receive_text("  ".to_owned()).unwrap_err();
        let long = "x".repeat(TEXT_LIMIT + 1);
        assert!(share.receive_text(long).is_err());
        assert_eq!(share.texts(), ["验证码 1234"]);

        share.receive_text("再来一句".to_owned()).unwrap();
        share.receive_text("验证码 1234".to_owned()).unwrap();
        assert_eq!(share.texts(), ["验证码 1234", "再来一句", "验证码 1234"]);
    }

    #[test]
    fn a_range_is_read_or_refused() {
        assert_eq!(parse_range("bytes=0-99", 1000), ByteRange::Part(0, 100));
        assert_eq!(parse_range("bytes=500-", 1000), ByteRange::Part(500, 500));
        assert_eq!(parse_range("bytes=-100", 1000), ByteRange::Part(900, 100));
        assert_eq!(parse_range("bytes=-5000", 1000), ByteRange::Part(0, 1000));
        assert_eq!(
            parse_range("bytes=900-5000", 1000),
            ByteRange::Part(900, 100)
        );
        assert_eq!(parse_range("bytes=1000-", 1000), ByteRange::Unsatisfiable);
        assert_eq!(parse_range("bytes=900-800", 1000), ByteRange::Unsatisfiable);
        assert_eq!(parse_range("bytes=0-99,200-299", 1000), ByteRange::Whole);
        assert_eq!(parse_range("items=0-9", 1000), ByteRange::Whole);
        assert_eq!(parse_range("garbage", 1000), ByteRange::Whole);
    }
}
