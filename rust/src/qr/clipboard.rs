//! The picture on the Windows clipboard, as the bytes of an image file.

use std::thread;
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5};

use super::decode_image;

/// Reads every QR code in the picture on the clipboard. `Err` says why
/// there was none to read.
pub fn read() -> Result<Vec<String>, String> {
    decode_image(&clipboard_image()?)
}

/// The picture on the clipboard as the bytes of an image file: a PNG when
/// the copying application left one, else a BMP made of its bitmap.
fn clipboard_image() -> Result<Vec<u8>, String> {
    // SAFETY: the clipboard is closed below on every path, and the memory
    // read through its handle is only copied while it is open.
    unsafe {
        // Another program may hold the clipboard for a moment: give it time.
        let mut opened = false;
        for _ in 0..8 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        if !opened {
            return Err("剪贴板正被别的程序占用，请稍后再试".to_owned());
        }
        let picture = read_open();
        let _ = CloseClipboard();
        picture
    }
}

/// SAFETY: the clipboard is open on this thread.
unsafe fn read_open() -> Result<Vec<u8>, String> {
    // A PNG keeps every pixel as it was, so it goes first.
    let name: Vec<u16> = "PNG\0".encode_utf16().collect();
    let png = RegisterClipboardFormatW(PCWSTR(name.as_ptr()));
    if png != 0 {
        if let Some(bytes) = take(png) {
            return Ok(bytes);
        }
    }
    for format in [CF_DIBV5.0 as u32, CF_DIB.0 as u32] {
        if let Some(dib) = take(format) {
            return dib_to_bmp(&dib).ok_or_else(|| "剪贴板里的图片读不出来".to_owned());
        }
    }
    Err("剪贴板里没有图片".to_owned())
}

/// Copies what the clipboard holds under `format`; `None` when it holds
/// nothing under it.
///
/// SAFETY: the clipboard is open on this thread.
unsafe fn take(format: u32) -> Option<Vec<u8>> {
    IsClipboardFormatAvailable(format).ok()?;
    let handle = GetClipboardData(format).ok()?;
    let memory = HGLOBAL(handle.0);
    let size = GlobalSize(memory);
    let data = GlobalLock(memory);
    if data.is_null() || size == 0 {
        return None;
    }
    let bytes = std::slice::from_raw_parts(data as *const u8, size).to_vec();
    let _ = GlobalUnlock(memory);
    Some(bytes)
}

/// A DIB (the clipboard's bitmap format) as a BMP file: the same bytes
/// behind the 14-byte file header that says where the pixels start.
pub fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    const FILE_HEADER: usize = 14;
    const INFO_HEADER: usize = 40;
    let word = |at: usize| Some(u16::from_le_bytes(dib.get(at..at + 2)?.try_into().ok()?));
    let double = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    // BITMAPINFOHEADER (40), or the V4 (108) and V5 (124) sizes that
    // follow it; the ancient core header is not met on a clipboard.
    let header = double(0)? as usize;
    if !matches!(header, INFO_HEADER | 108 | 124) || dib.len() < header {
        return None;
    }
    let bits = word(14)?;
    if bits > 32 {
        return None;
    }
    // The colour table, for the few-pixel palettes that have one.
    let mut pixels = FILE_HEADER + header;
    if bits <= 8 {
        let mut colours = double(32)?;
        if colours == 0 || colours > 256 {
            colours = 1 << bits;
        }
        pixels += colours as usize * 4;
    } else if header == INFO_HEADER && double(16)? == 3 {
        // BI_BITFIELDS: three masks sit between the header and the pixels.
        pixels += 12;
    }
    if dib.len() < pixels {
        return None;
    }
    let mut bmp = Vec::with_capacity(FILE_HEADER + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&((FILE_HEADER + dib.len()) as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&(pixels as u32).to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of a QR code in the BMP file format.
    fn code_as_bmp() -> Vec<u8> {
        use std::io::Cursor;
        let code = qrcode::QrCode::new(b"WIFI:T:WPA;S:clip;P:secret12;;").unwrap();
        let width = code.width() as u32;
        let quiet = 4;
        let mut image =
            image::GrayImage::from_pixel(width + 2 * quiet, width + 2 * quiet, image::Luma([255]));
        for (i, color) in code.into_colors().iter().enumerate() {
            if matches!(color, qrcode::Color::Dark) {
                image.put_pixel(
                    i as u32 % width + quiet,
                    i as u32 / width + quiet,
                    image::Luma([0]),
                );
            }
        }
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(image)
            .write_to(&mut out, image::ImageFormat::Bmp)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_dib_becomes_the_file_it_was_cut_from() {
        let bmp = code_as_bmp();
        // A BMP without its file header is what the clipboard hands out.
        assert_eq!(dib_to_bmp(&bmp[14..]).as_deref(), Some(&bmp[..]));
        assert_eq!(dib_to_bmp(&bmp[14..]).unwrap()[54..], bmp[54..]);

        // A code read off the rebuilt file is the one in the picture.
        assert_eq!(
            decode_image(&dib_to_bmp(&bmp[14..]).unwrap()).unwrap(),
            ["WIFI:T:WPA;S:clip;P:secret12;;"]
        );
    }

    #[test]
    fn what_is_no_dib_makes_no_file() {
        assert!(dib_to_bmp(&[]).is_none());
        // The core header, 12 bytes, is refused.
        assert!(dib_to_bmp(&12u32.to_le_bytes()).is_none());
        // A header that says more than there is.
        let mut short = 40u32.to_le_bytes().to_vec();
        short.extend_from_slice(&[0; 8]);
        assert!(dib_to_bmp(&short).is_none());
    }
}
