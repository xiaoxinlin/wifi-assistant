//! Reading QR codes: out of a picture, and the `WIFI:` text some of them
//! carry (the format of [crate::wifi::profile::qr_payload]).

use crate::api::model::WifiQr;

/// Reads the `WIFI:` text a join-QR-code carries; `None` for anything else.
///
/// Fields are separated by `;`, keys from values by the first `:`, and `\`
/// escapes those characters inside a value — the same rules the text is
/// written with.
pub fn parse_wifi(text: &str) -> Option<WifiQr> {
    let body = text
        .strip_prefix("WIFI:")
        .or_else(|| text.strip_prefix("wifi:"))?;
    let mut ssid = None;
    let mut auth = "nopass".to_owned();
    let mut password = String::new();
    let mut hidden = false;
    for field in split_raw(body, ';') {
        let Some((key, value)) = divide_escaped(field, ':') else {
            continue;
        };
        match key.trim().to_ascii_uppercase().as_str() {
            "S" => ssid = Some(value),
            "T" => auth = value,
            "P" => password = value,
            "H" => hidden = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    ssid.map(|ssid| WifiQr {
        ssid,
        auth,
        password,
        hidden,
    })
}

/// Splits `text` at every `separator` that is not escaped, leaving the
/// pieces as they are written.
fn split_raw(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        match c {
            // Whatever follows a backslash is not a separator.
            '\\' => {
                chars.next();
            }
            c if c == separator => {
                parts.push(&text[start..index]);
                start = index + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// Resolves the escapes of `text` (`\x` is `x`, whatever `x` is).
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' {
            chars.next().unwrap_or(c)
        } else {
            c
        });
    }
    out
}

/// `text` before and after the first `separator` that is not escaped, with
/// the escapes resolved; `None` when there is no such separator.
fn divide_escaped(text: &str, separator: char) -> Option<(String, String)> {
    let mut parts = split_raw(text, separator);
    if parts.len() < 2 {
        return None;
    }
    // Only the first one divides: a value may hold the separator, escaped.
    let value = parts.split_off(1).join(&separator.to_string());
    Some((unescape(parts[0]), unescape(&value)))
}

/// The text of every QR code in a picture, in reading order and without
/// repeats. Empty when there is none.
pub fn decode_image(bytes: &[u8]) -> Result<Vec<String>, String> {
    let image = image::load_from_memory(bytes).map_err(|e| format!("读不出这张图片：{e}"))?;
    let mut prepared = rqrr::PreparedImage::prepare(image.to_luma8());
    let mut found = Vec::new();
    for grid in prepared.detect_grids() {
        if let Ok((_, content)) = grid.decode() {
            if !found.contains(&content) {
                found.push(content);
            }
        }
    }
    Ok(found)
}

/// The text of every QR code in the clipboard's picture, in reading order
/// and without repeats. `Err` says why there was no picture to read.
#[cfg(windows)]
pub fn decode_clipboard() -> Result<Vec<String>, String> {
    clipboard::read()
}

#[cfg(windows)]
mod clipboard;

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of `text`'s QR code: every module `scale` pixels wide, with
    /// a quiet zone, as a PNG.
    fn png_of(text: &str, scale: u32) -> Vec<u8> {
        let code = qrcode::QrCode::new(text.as_bytes()).unwrap();
        let width = code.width() as u32;
        let quiet = 4;
        // White paper: the quiet zone around the code must be light.
        let mut image = image::GrayImage::from_pixel(
            (width + 2 * quiet) * scale,
            (width + 2 * quiet) * scale,
            image::Luma([255]),
        );
        for (i, color) in code.into_colors().iter().enumerate() {
            let dark = matches!(color, qrcode::Color::Dark);
            let (x, y) = (
                (i as u32 % width + quiet) * scale,
                (i as u32 / width + quiet) * scale,
            );
            for dy in 0..scale {
                for dx in 0..scale {
                    image.put_pixel(x + dx, y + dy, image::Luma([if dark { 0 } else { 255 }]));
                }
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(image)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn reads_a_wifi_code_out_of_a_picture() {
        let png = png_of("WIFI:T:WPA;S:家里;P:p\\;ass;;", 4);

        let found = decode_image(&png).unwrap();

        assert_eq!(found, [r"WIFI:T:WPA;S:家里;P:p\;ass;;"]);
        let wifi = parse_wifi(&found[0]).unwrap();
        assert_eq!(wifi.ssid, "家里");
        assert_eq!(wifi.password, "p;ass");
        assert!(!wifi.hidden);
    }

    #[test]
    fn a_picture_without_a_code_reads_nothing() {
        let blank = image::GrayImage::from_pixel(200, 200, image::Luma([255]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(blank)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();

        assert!(decode_image(&out.into_inner()).unwrap().is_empty());
    }

    #[test]
    fn a_picture_that_is_no_picture_is_an_error() {
        assert!(decode_image(b"not a png").is_err());
    }

    #[test]
    fn the_wifi_text_is_parsed_the_way_it_is_written() {
        let wifi = parse_wifi("WIFI:T:nopass;S:Guest;P:;H:true;;").unwrap();
        assert_eq!(wifi.ssid, "Guest");
        assert_eq!(wifi.auth, "nopass");
        assert!(wifi.password.is_empty());
        assert!(wifi.hidden);

        let wifi = parse_wifi(r#"WIFI:T:WEP;S:my\:ssid\;1;P:p\\ass\;word;;"#).unwrap();
        assert_eq!(wifi.ssid, r"my:ssid;1");
        assert_eq!(wifi.password, r"p\ass;word");
        assert_eq!(wifi.auth, "WEP");
    }

    #[test]
    fn anything_else_is_no_wifi_code() {
        assert!(parse_wifi("https://example.com").is_none());
        assert!(parse_wifi("WIFI:T:WPA;P:secret;;").is_none(), "no name");
        assert!(parse_wifi("").is_none());
    }
}
