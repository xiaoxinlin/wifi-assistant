//! Reading QR codes.

use crate::api::model::QrReading;

fn readings(payloads: Vec<String>) -> Vec<QrReading> {
    payloads
        .into_iter()
        .map(|payload| QrReading {
            wifi: crate::qr::parse_wifi(&payload),
            payload,
        })
        .collect()
}

/// Reads every QR code in a picture, each with its `WIFI:` facts when it has
/// any. Empty when the picture shows no code.
pub fn qr_read(path: String) -> Result<Vec<QrReading>, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("读不出这张图片：{e}"))?;
    Ok(readings(crate::qr::decode_image(&bytes)?))
}

/// Reads every QR code in the picture on the clipboard, as [qr_read] does
/// for a picture file. Only Windows has a picture on its clipboard that an
/// app may read.
pub fn qr_read_clipboard() -> Result<Vec<QrReading>, String> {
    #[cfg(windows)]
    return Ok(readings(crate::qr::decode_clipboard()?));
    #[cfg(not(windows))]
    Err("这个平台读不了剪贴板里的图片：请把图片存成文件，再从文件读取".to_owned())
}
