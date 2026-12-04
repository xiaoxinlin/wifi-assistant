//! Channel numbers, bands, and how crowded each channel is. Pure arithmetic
//! on the facts a scan reports, so every rule here is unit-tested.

use crate::api::model::{ChannelLoad, ChannelPlan, WlanNetwork};

/// Channels a 20 MHz network occupies on the 2.4 GHz band: its own number
/// and two on each side.
const OVERLAP_24: u32 = 2;

/// The usual channel numbers of the 2.4 GHz band.
const CANDIDATES_24: [u32; 3] = [1, 6, 11];

/// Channels of the 5 GHz band that need no radar detection, so any router
/// may use them.
const CANDIDATES_5: [u32; 9] = [36, 40, 44, 48, 149, 153, 157, 161, 165];

/// Every 20 MHz channel of the 5 GHz band, radar-detecting ones included.
const CHANNELS_5: [u32; 25] = [
    36, 40, 44, 48, 52, 56, 60, 64, 100, 104, 108, 112, 116, 120, 124, 128, 132, 136, 140, 144,
    149, 153, 157, 161, 165,
];

/// IEEE channel of a centre frequency in kHz; 0 when it is not a Wi-Fi
/// channel.
pub fn channel_from_khz(khz: u32) -> u32 {
    match khz {
        2_412_000..=2_483_000 => (khz - 2_407_000) / 5_000,
        2_484_000 => 14,
        5_000_000..=5_925_000 => (khz - 5_000_000) / 5_000,
        5_925_001..=7_125_000 => (khz - 5_950_000) / 5_000,
        _ => 0,
    }
}

/// Centre frequency of a channel in kHz, or 0 for channels outside the
/// bands. Channel numbers alone cannot tell 2.4 GHz from 6 GHz, so the
/// caller passes the band it means.
pub fn channel_to_khz(band: &str, channel: u32) -> u32 {
    match (band, channel) {
        ("2.4G", 14) => 2_484_000,
        ("2.4G", c) if (1..=13).contains(&c) => 2_407_000 + c * 5_000,
        ("5G", c) if (1..=177).contains(&c) => 5_000_000 + c * 5_000,
        ("6G", c) if (1..=233).contains(&c) && c % 4 == 1 => 5_950_000 + c * 5_000,
        _ => 0,
    }
}

/// Band of a centre frequency in kHz: "2.4G", "5G", "6G", or "" outside the
/// Wi-Fi range.
pub fn band_of_khz(khz: u32) -> &'static str {
    match khz {
        2_400_000..=2_499_999 => "2.4G",
        5_000_000..=5_924_999 => "5G",
        5_925_000..=7_124_999 => "6G",
        _ => "",
    }
}

/// Signal quality (0–100) for a strength in dBm.
pub fn quality_from_rssi(rssi: i32) -> u32 {
    (2 * (rssi + 100)).clamp(0, 100) as u32
}

/// Strength in dBm for a signal quality (0–100).
pub fn rssi_from_quality(quality: u32) -> i32 {
    (quality / 2) as i32 - 100
}

/// Whether a channel carries a network. On 2.4 GHz the channels overlap, so
/// a network is also heard two channels away; on the higher bands only the
/// channel itself counts (the scan does not report how wide a network is).
fn carries(network: &WlanNetwork, band: &str, channel: u32) -> bool {
    network.band == band
        && if band == "2.4G" {
            network.channel.abs_diff(channel) <= OVERLAP_24
        } else {
            network.channel == channel
        }
}

fn load(networks: &[WlanNetwork], band: &str, channel: u32) -> ChannelLoad {
    let hits: Vec<&WlanNetwork> = networks
        .iter()
        .filter(|n| carries(n, band, channel))
        .collect();
    // Networks pile up like independent chances of interference: one
    // full-strength network fills 60%, a weak one adds little, and a crowded
    // channel approaches 100% without ever being indistinguishable from a
    // slightly fuller one.
    let clear = hits.iter().fold(1.0f64, |clear, n| {
        let strength = f64::from(n.signal) / 100.0;
        clear * (1.0 - 0.6 * strength * strength)
    });
    ChannelLoad {
        channel,
        band: band.to_owned(),
        networks: u32::try_from(hits.len()).unwrap_or(u32::MAX),
        load: ((1.0 - clear) * 100.0).round().clamp(0.0, 100.0) as u32,
    }
}

fn plan_for(
    networks: &[WlanNetwork],
    band: &str,
    channels: &[u32],
    candidates: &[u32],
) -> ChannelPlan {
    let loads: Vec<ChannelLoad> = channels.iter().map(|&c| load(networks, band, c)).collect();
    let recommended = candidates
        .iter()
        .copied()
        .filter(|c| channels.contains(c))
        .min_by_key(|c| {
            loads
                .iter()
                .find(|l| l.channel == *c)
                .map_or(u32::MAX, |l| l.load)
        })
        .unwrap_or(0);
    ChannelPlan {
        band: band.to_owned(),
        loads,
        recommended,
    }
}

/// Crowding of every channel, per band. The 2.4 GHz and 5 GHz bands are
/// always reported (empty when nothing was heard); 6 GHz only when a network
/// was found there.
pub fn plan(networks: &[WlanNetwork]) -> Vec<ChannelPlan> {
    let mut plans = vec![
        plan_for(
            networks,
            "2.4G",
            &(1..=13).collect::<Vec<u32>>(),
            &CANDIDATES_24,
        ),
        {
            let mut channels = CHANNELS_5.to_vec();
            for n in networks.iter().filter(|n| n.band == "5G") {
                if !channels.contains(&n.channel) && n.channel > 0 {
                    channels.push(n.channel);
                }
            }
            channels.sort_unstable();
            plan_for(networks, "5G", &channels, &CANDIDATES_5)
        },
    ];
    let six: Vec<u32> = networks
        .iter()
        .filter(|n| n.band == "6G" && n.channel > 0)
        .flat_map(|n| [n.channel - 4, n.channel, n.channel + 4])
        .filter(|c| (1..=233).contains(c))
        .collect();
    if !six.is_empty() {
        let mut channels = six;
        channels.sort_unstable();
        channels.dedup();
        plans.push(plan_for(networks, "6G", &channels, &channels));
    }
    plans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ap(ssid: &str, channel: u32, freq_khz: u32, signal: u32) -> WlanNetwork {
        WlanNetwork {
            ssid: ssid.to_owned(),
            bssid: String::new(),
            signal,
            rssi: rssi_from_quality(signal),
            channel,
            frequency_khz: freq_khz,
            band: band_of_khz(freq_khz).to_owned(),
            phy: "n".to_owned(),
            auth: String::new(),
            cipher: String::new(),
            secured: true,
            has_profile: false,
        }
    }

    #[test]
    fn frequencies_map_to_channels_and_back() {
        assert_eq!(channel_from_khz(2_412_000), 1);
        assert_eq!(channel_from_khz(2_437_000), 6);
        assert_eq!(channel_from_khz(2_462_000), 11);
        assert_eq!(channel_from_khz(2_484_000), 14);
        assert_eq!(channel_from_khz(5_180_000), 36);
        assert_eq!(channel_from_khz(5_715_000), 143);
        assert_eq!(channel_from_khz(5_955_000), 1);
        assert_eq!(channel_from_khz(2_400_000), 0);
        assert_eq!(channel_to_khz("2.4G", 1), 2_412_000);
        assert_eq!(channel_to_khz("2.4G", 14), 2_484_000);
        assert_eq!(channel_to_khz("5G", 153), 5_765_000);
        assert_eq!(channel_to_khz("6G", 5), 5_975_000);
        assert_eq!(channel_to_khz("5G", 0), 0);
        assert_eq!(band_of_khz(2_412_000), "2.4G");
        assert_eq!(band_of_khz(5_180_000), "5G");
        assert_eq!(band_of_khz(5_955_000), "6G");
        assert_eq!(band_of_khz(900_000), "");
    }

    #[test]
    fn signal_conversions_round_trip() {
        assert_eq!(quality_from_rssi(-50), 100);
        assert_eq!(quality_from_rssi(-70), 60);
        assert_eq!(quality_from_rssi(-30), 100);
        assert_eq!(quality_from_rssi(-110), 0);
        assert_eq!(rssi_from_quality(60), -70);
    }

    #[test]
    fn channels_overlap_on_2_4ghz_only() {
        // Three APs: channel 1, channel 6, and a weak one on channel 7.
        let nets = [
            ap("a", 1, 2_412_000, 80),
            ap("b", 6, 2_437_000, 60),
            ap("c", 7, 2_442_000, 20),
        ];
        let plans = plan(&nets);
        let p24 = &plans[0];
        let of = |c: u32| p24.loads.iter().find(|l| l.channel == c).unwrap();
        assert_eq!(of(1).networks, 1, "channel 1 only hears the AP on 1");
        assert_eq!(of(3).networks, 1, "channel 3 still overlaps channel 1");
        assert_eq!(
            of(4).networks,
            1,
            "channel 4 is out of reach of 1 but not of 6"
        );
        assert_eq!(of(6).networks, 2, "channel 6 hears the AP on 7");
        assert_eq!(of(11).networks, 0);
        assert_eq!(of(1).load, 38, "one 80% network: 1 - (1 - 0.6 * 0.8^2)");
        assert_eq!(of(6).load, 23, "a 60% and a 20% network: 1 - 0.784 * 0.976");
        assert_eq!(p24.recommended, 11, "the empty usual channel wins");
    }

    #[test]
    fn crowded_channels_stay_tellable_apart() {
        // A dense neighbourhood: thirteen networks of mixed strength.
        let nets = [
            ap("a", 1, 2_412_000, 87),
            ap("b", 5, 2_432_000, 78),
            ap("c", 6, 2_437_000, 88),
            ap("d", 7, 2_442_000, 53),
            ap("e", 11, 2_462_000, 93),
            ap("f", 11, 2_462_000, 80),
        ];
        let plans = plan(&nets);
        let p24 = &plans[0];
        let of = |c: u32| p24.loads.iter().find(|l| l.channel == c).unwrap();
        assert_eq!(of(11).load, 70);
        assert_eq!(of(1).load, 45);
        assert_eq!(of(6).load, 72);
        assert_eq!(p24.recommended, 1, "the least busy of 1, 6 and 11");
    }

    #[test]
    fn five_ghz_counts_only_the_same_channel() {
        let nets = [
            ap("x", 36, 5_180_000, 90),
            ap("y", 40, 5_200_000, 90),
            ap("z", 149, 5_745_000, 40),
        ];
        let plans = plan(&nets);
        assert_eq!(plans.len(), 2, "no 6 GHz network, no 6 GHz plan");
        let p5 = &plans[1];
        let of = |c: u32| p5.loads.iter().find(|l| l.channel == c).unwrap();
        assert_eq!(of(36).networks, 1);
        assert_eq!(of(36).load, 49);
        assert_eq!(of(40).networks, 1);
        assert_eq!(of(44).networks, 0);
        assert_eq!(of(52).networks, 0);
        assert_eq!(
            p5.recommended, 44,
            "first empty candidate, radar channels skipped"
        );
        assert_eq!(p5.loads.len(), 25);
    }

    #[test]
    fn six_ghz_plan_covers_seen_channels() {
        let nets = [ap("six", 37, 6_135_000, 70)];
        let plans = plan(&nets);
        assert_eq!(plans.len(), 3);
        let p6 = &plans[2];
        assert_eq!(p6.band, "6G");
        let channels: Vec<u32> = p6.loads.iter().map(|l| l.channel).collect();
        assert_eq!(channels, vec![33, 37, 41]);
        assert_eq!(p6.recommended, 33);
    }

    #[test]
    fn empty_scan_still_reports_both_common_bands() {
        let plans = plan(&[]);
        assert_eq!(plans.len(), 2);
        assert!(plans
            .iter()
            .all(|p| p.loads.iter().all(|l| l.networks == 0)));
        assert_eq!(plans[0].recommended, 1);
        assert_eq!(plans[1].recommended, 36);
    }
}
