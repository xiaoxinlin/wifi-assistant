//! The HTTP client the tools share.

use std::error::Error;
use std::sync::Once;

/// Installs `ring` as the TLS crypto provider the first time a client is
/// built.
static CRYPTO: Once = Once::new();

/// A client that goes straight to the network: no proxy, so a measurement
/// is of the connection and not of a proxy, and no environment surprises.
/// `ring` on purpose: it builds everywhere (no cmake, no nasm). The
/// deprecation only says it lacks post-quantum key exchange.
#[allow(deprecated)]
pub fn client() -> Result<reqwest::Client, String> {
    CRYPTO.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
    reqwest::Client::builder()
        .no_proxy()
        .user_agent(concat!("wifi-assistant/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("无法创建 HTTP 客户端：{e}"))
}

/// Fetches a URL and reports the status code, with a time limit. The body
/// is not kept.
pub async fn status(client: &reqwest::Client, url: &str, timeout_ms: u64) -> Result<u16, String> {
    let response = client
        .get(url)
        .timeout(std::time::Duration::from_millis(timeout_ms))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "连接超时".to_owned()
            } else {
                format!("连接失败：{}", shorten(e))
            }
        })?;
    Ok(response.status().as_u16())
}

/// An error without the URL it mentions.
fn shorten(error: reqwest::Error) -> String {
    match error.source() {
        Some(source) => source.to_string(),
        None => error.without_url().to_string(),
    }
}
