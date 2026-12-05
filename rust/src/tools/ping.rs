//! ICMP echo requests sent one after another, with running statistics.

use std::time::Duration;

use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use crate::api::model::{PingReply, PingStats};
use crate::lan::now_ms;
use crate::sys;

/// How long to wait for one reply.
pub const TIMEOUT_MS: u32 = 2000;

/// Running statistics of a ping run.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    received: u32,
    min_ms: Option<u32>,
    max_ms: u32,
    total_ms: u64,
}

impl Tally {
    pub fn record(&mut self, rtt_ms: Option<u32>) {
        let Some(rtt) = rtt_ms else {
            return;
        };
        self.received += 1;
        self.min_ms = Some(self.min_ms.map_or(rtt, |min| min.min(rtt)));
        self.max_ms = self.max_ms.max(rtt);
        self.total_ms += u64::from(rtt);
    }

    pub fn stats(&self, sent: u32) -> PingStats {
        let avg_ms = if self.received == 0 {
            0
        } else {
            u32::try_from(self.total_ms / u64::from(self.received)).unwrap_or(u32::MAX)
        };
        let loss_percent = (sent - self.received) * 100 / sent.max(1);
        PingStats {
            sent,
            received: self.received,
            loss_percent,
            min_ms: self.min_ms.unwrap_or(0),
            avg_ms,
            max_ms: self.max_ms,
        }
    }
}

/// Pings `host` `count` times, `interval` apart, reporting each reply.
pub async fn run(
    host: String,
    count: u32,
    interval: Duration,
    token: CancellationToken,
    mut sink: impl FnMut(PingReply),
) -> Result<(), String> {
    let ip = tokio::task::spawn_blocking(move || super::resolve_ipv4(&host))
        .await
        .map_err(|e| e.to_string())??;
    let address = ip.to_string();
    let mut tally = Tally::default();
    for seq in 1..=count {
        if token.is_cancelled() {
            break;
        }
        let reply = tokio::select! {
            reply = tokio::task::spawn_blocking(move || sys::echo_blocking(ip, TIMEOUT_MS, 64)) => {
                reply.unwrap_or(None)
            }
            _ = token.cancelled() => break,
        };
        let rtt_ms = reply.map(|r| r.rtt_ms);
        let ttl = reply.map_or(0, |r| r.ttl);
        tally.record(rtt_ms);
        let last = seq == count;
        sink(PingReply {
            seq,
            at_ms: now_ms(),
            rtt_ms,
            ttl,
            address: address.clone(),
            stats: last.then(|| tally.stats(count)),
        });
        if !last {
            tokio::select! {
                _ = token.cancelled() => break,
                _ = sleep(interval) => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    #[test]
    fn tally_turns_replies_into_statistics() {
        let mut tally = Tally::default();
        assert_eq!(
            tally.stats(0),
            PingStats {
                sent: 0,
                received: 0,
                loss_percent: 0,
                min_ms: 0,
                avg_ms: 0,
                max_ms: 0
            }
        );

        tally.record(Some(12));
        tally.record(None);
        tally.record(Some(30));
        tally.record(Some(18));
        assert_eq!(
            tally.stats(4),
            PingStats {
                sent: 4,
                received: 3,
                loss_percent: 25,
                min_ms: 12,
                avg_ms: 20,
                max_ms: 30
            }
        );
    }

    #[test]
    fn time_between_replies_is_the_interval() {
        // The loop structure only: one ping of the loopback address takes
        // well under the interval, so two pings must take at least one
        // interval in total.
        let start = Instant::now();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(run(
                "127.0.0.1".to_owned(),
                2,
                Duration::from_millis(30),
                CancellationToken::new(),
                |_| {},
            ))
            .unwrap();
        assert!(start.elapsed() >= Duration::from_millis(30));
    }
}
