//! Traceroute: ICMP echo requests with a rising TTL, reporting whichever
//! node gives up on them. One probe is one `IcmpSendEcho` with a time to
//! live, which a standard user may send, and its answer names the router.

#[cfg(windows)]
use std::collections::BTreeMap;
use std::net::Ipv4Addr;

#[cfg(windows)]
use futures_util::stream::{FuturesUnordered, StreamExt};
#[cfg(windows)]
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::api::model::TraceHop;
#[cfg(windows)]
use crate::sys;

/// Probes per hop, as `tracert` sends.
pub const PROBES: u8 = 3;

/// How long one probe waits for an answer.
pub const HOP_TIMEOUT_MS: u32 = 1500;

/// Hops probed at the same time. A silent hop then costs one wait whatever
/// its position, where `tracert` waits three times over for each of them.
#[cfg(windows)]
const WINDOW: usize = 4;

/// One probe's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HopAnswer {
    pub from: Ipv4Addr,
    pub rtt_ms: u32,
    /// The destination itself answered.
    pub final_reply: bool,
}

/// The destination's echo reply, or the router that reported dropping the
/// probe; only Windows sends the low-TTL probe this converts.
#[cfg(windows)]
impl From<sys::Probe> for HopAnswer {
    fn from(probe: sys::Probe) -> Self {
        Self {
            from: probe.from,
            rtt_ms: probe.rtt_ms,
            final_reply: probe.reached,
        }
    }
}

/// The hop as the UI sees it: every address that answered, and the
/// round-trip time of each probe.
pub fn hop_event(hop: u8, answers: &[Option<HopAnswer>], final_hop: bool) -> TraceHop {
    let mut addresses: Vec<String> = Vec::new();
    for answer in answers.iter().flatten() {
        let address = answer.from.to_string();
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    let reached = answers
        .iter()
        .any(|a| a.as_ref().is_some_and(|a| a.final_reply));
    TraceHop {
        hop,
        rtts_ms: answers
            .iter()
            .map(|a| a.as_ref().map(|a| a.rtt_ms))
            .collect(),
        addresses,
        reached,
        done: reached || final_hop,
    }
}

/// The hops that answered before their turn, so the route is still shown
/// in order.
#[cfg(windows)]
struct Ready {
    /// The lowest hop not shown yet.
    next: u8,
    answered: BTreeMap<u8, Vec<Option<HopAnswer>>>,
}

#[cfg(windows)]
impl Ready {
    fn new() -> Self {
        Self {
            next: 1,
            answered: BTreeMap::new(),
        }
    }

    /// Shows `hop`, and whatever later hops were waiting behind it. Returns
    /// the hop that reached the destination, if it was among them.
    fn show(
        &mut self,
        hop: u8,
        answers: Vec<Option<HopAnswer>>,
        max_hops: u8,
        sink: &mut impl FnMut(TraceHop),
    ) -> Option<u8> {
        self.answered.insert(hop, answers);
        loop {
            let answers = self.answered.remove(&self.next)?;
            let event = hop_event(self.next, &answers, self.next >= max_hops);
            let reached = event.reached;
            self.next += 1;
            sink(event);
            if reached {
                return Some(self.next - 1);
            }
        }
    }
}

/// The probes of one hop, sent at the same time.
#[cfg(windows)]
async fn probe_hop(target: Ipv4Addr, hop: u8) -> Vec<Option<HopAnswer>> {
    let probes = (0..PROBES).map(|_| {
        tokio::task::spawn_blocking(move || sys::probe_blocking(target, HOP_TIMEOUT_MS, hop))
    });
    futures_util::future::join_all(probes)
        .await
        .into_iter()
        .map(|answer| match answer {
            Ok(probe) => probe.map(HopAnswer::from),
            Err(_) => None,
        })
        .collect()
}

/// Traces the route to `target`, showing one hop after another until the
/// destination answers or `max_hops` is spent.
pub async fn run(
    target: Ipv4Addr,
    max_hops: u8,
    token: CancellationToken,
    sink: impl FnMut(TraceHop) + Send,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut sink = sink;
        let mut ready = Ready::new();
        let mut running: FuturesUnordered<JoinHandle<(u8, Vec<Option<HopAnswer>>)>> =
            FuturesUnordered::new();
        let mut started = 0u8;
        loop {
            while running.len() < WINDOW && started < max_hops {
                started += 1;
                running.push(tokio::spawn(async move {
                    (started, probe_hop(target, started).await)
                }));
            }
            let finished = tokio::select! {
                finished = running.next() => finished,
                _ = token.cancelled() => break,
            };
            let Some(Ok((hop, answers))) = finished else {
                break;
            };
            if ready.show(hop, answers, max_hops, &mut sink).is_some() {
                break;
            }
        }
        for probe in running {
            probe.abort();
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (target, max_hops, token, sink);
        Err("此平台暂不支持路由追踪".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(from: [u8; 4], rtt_ms: u32, final_reply: bool) -> Option<HopAnswer> {
        Some(HopAnswer {
            from: Ipv4Addr::from(from),
            rtt_ms,
            final_reply,
        })
    }

    #[test]
    fn a_hop_lists_who_answered_and_how_long_it_took() {
        let hop = hop_event(
            2,
            &[
                answer([10, 0, 0, 1], 10, false),
                None,
                answer([10, 0, 0, 1], 12, false),
            ],
            false,
        );
        assert_eq!(hop.hop, 2);
        assert_eq!(hop.addresses, vec!["10.0.0.1"]);
        assert_eq!(hop.rtts_ms, vec![Some(10), None, Some(12)]);
        assert!(!hop.reached && !hop.done);

        let silent = hop_event(3, &[None, None, None], false);
        assert!(silent.addresses.is_empty());
        assert_eq!(silent.rtts_ms, vec![None, None, None]);
        assert!(!silent.done);

        // The last hop allowed ends the trace, reached or not.
        assert!(hop_event(30, &[None, None, None], true).done);
    }

    #[cfg(windows)]
    #[test]
    fn hops_answer_out_of_order_but_are_shown_in_order() {
        let mut shown = Vec::new();
        let mut ready = Ready::new();
        // Hop 2 answered first: nothing is shown until hop 1 is in.
        assert_eq!(
            ready.show(2, vec![answer([1, 1, 1, 2], 5, false); 3], 8, &mut |hop| {
                shown.push(hop.hop)
            }),
            None
        );
        assert_eq!(
            ready.show(3, vec![None; 3], 8, &mut |hop| shown.push(hop.hop)),
            None
        );
        assert!(shown.is_empty());
        let reached = ready.show(
            1,
            vec![None, answer([1, 1, 1, 1], 2, false), None],
            8,
            &mut |hop| shown.push(hop.hop),
        );
        assert_eq!(reached, None);
        assert_eq!(shown, vec![1, 2, 3]);
        assert!(ready.answered.is_empty());

        // The destination ends the trace, and is marked as the last hop.
        let reached = ready.show(
            4,
            vec![answer([1, 1, 1, 9], 20, true), None, None],
            8,
            &mut |hop| {
                assert!(hop.done);
                shown.push(hop.hop)
            },
        );
        assert_eq!(reached, Some(4));
        assert_eq!(shown, vec![1, 2, 3, 4]);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_trace_of_the_loopback_address_ends_at_the_first_hop() {
        // Loopback answers at any TTL, so the destination is the first hop.
        let mut hops = Vec::new();
        run(Ipv4Addr::LOCALHOST, 4, CancellationToken::new(), |hop| {
            hops.push(hop.hop)
        })
        .await
        .unwrap();
        assert_eq!(hops, vec![1]);
    }
}
