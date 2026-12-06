//! Reading QR codes.

use crate::api::model::QrReading;

fn reading(payload: String) -> QrReading {
    QrReading {
        wifi: crate::qr::parse_wifi(&payload),
        payload,
    }
}

/// Reads every QR code in a picture, each with its `WIFI:` facts when it has
/// any. Empty when the picture shows no code.
pub fn qr_read(path: String) -> Result<Vec<QrReading>, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("读不出这张图片：{e}"))?;
    Ok(crate::qr::decode_image(&bytes)?
        .into_iter()
        .map(reading)
        .collect())
}

/// Reads every QR code in the picture on the clipboard, as [qr_read] does
/// for a picture file.
pub fn qr_read_clipboard() -> Result<Vec<QrReading>, String> {
    Ok(crate::qr::decode_clipboard()?
        .into_iter()
        .map(reading)
        .collect())
}
