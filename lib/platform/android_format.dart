import '../src/rust/api/model.dart';
import '../src/rust/api/wifi.dart';

// The Kotlin layer reports facts about Wi-Fi as plain maps, because that is
// all a platform channel carries. They are turned into the app's models
// here, with the core working out the channel, the band and the signal
// quality the way it does for Windows. Nothing here touches a channel, so
// every rule is tested without a device.

/// The text under `key`; empty when there is none.
String textOf(Map<Object?, Object?> raw, String key) => switch (raw[key]) {
  final String text => text,
  final num number => '$number',
  _ => '',
};

/// The whole number under `key`; 0 when there is none.
int intOf(Map<Object?, Object?> raw, String key) => switch (raw[key]) {
  final num number => number.round(),
  _ => 0,
};

/// Whether `key` says yes.
bool boolOf(Map<Object?, Object?> raw, String key) => raw[key] == true;

/// Channel, band and signal quality, as the core reads them off a scan's
/// frequency in MHz and strength in dBm.
Future<({int channel, String band, int signal})> radioOf(
  int frequencyMhz,
  int rssi,
) async {
  final khz = frequencyMhz * 1000;
  final (channel, band, signal) = await (
    wifiChannelFromKhz(frequencyKhz: khz),
    wifiBandFromKhz(frequencyKhz: khz),
    wifiQualityFromRssi(rssi: rssi),
  ).wait;
  return (channel: channel, band: band, signal: signal);
}

/// The generation a scan result says its network is. Android numbers them:
/// 1 for 802.11a/b, 2 for n, 4 for ac, 5 for ax, 6 for ad and 7 for be.
String phyOf(int standard, int frequencyMhz) => switch (standard) {
  1 => frequencyMhz < 2500 ? 'b' : 'a',
  2 => 'n',
  4 => 'ac',
  5 => 'ax',
  6 => 'ad',
  7 => 'be',
  _ => '',
};

/// The network the adapter is on.
Future<WifiConnection> connectionFrom(Map<Object?, Object?> raw) async {
  final frequency = intOf(raw, 'frequencyMhz');
  final rssi = intOf(raw, 'rssi');
  final radio = await radioOf(frequency, rssi);
  return WifiConnection(
    // There is the one adapter, and the system calls it Wi-Fi.
    interfaceName: 'Wi-Fi',
    ssid: textOf(raw, 'ssid'),
    bssid: textOf(raw, 'bssid'),
    signal: radio.signal,
    rssi: rssi,
    channel: radio.channel,
    frequencyKhz: frequency * 1000,
    band: radio.band,
    phy: phyOf(intOf(raw, 'standard'), frequency),
    // The link speed comes in Mbit/s.
    rxRateKbps: intOf(raw, 'rxMbps') * 1000,
    txRateKbps: intOf(raw, 'txMbps') * 1000,
    auth: textOf(raw, 'auth'),
    cipher: textOf(raw, 'cipher'),
    profile: '',
  );
}

/// One access point of a scan. `saved` are the names of the networks the
/// system remembers, which tell whether this one is among them.
Future<WlanNetwork> networkFrom(
  Map<Object?, Object?> raw, {
  required Set<String> saved,
}) async {
  final frequency = intOf(raw, 'frequencyMhz');
  final rssi = intOf(raw, 'rssi');
  final radio = await radioOf(frequency, rssi);
  final ssid = textOf(raw, 'ssid');
  final auth = textOf(raw, 'auth');
  return WlanNetwork(
    ssid: ssid,
    bssid: textOf(raw, 'bssid'),
    signal: radio.signal,
    rssi: rssi,
    channel: radio.channel,
    frequencyKhz: frequency * 1000,
    band: radio.band,
    phy: phyOf(intOf(raw, 'standard'), frequency),
    auth: auth,
    cipher: textOf(raw, 'cipher'),
    secured: auth != '开放',
    hasProfile: saved.contains(ssid),
  );
}

/// A reading of the link: nothing when the adapter is off the network.
Future<SignalSample> sampleFrom(Map<Object?, Object?> raw) async {
  final atMs = BigInt.from(intOf(raw, 'atMs'));
  if (!boolOf(raw, 'connected')) {
    return SignalSample(
      atMs: atMs,
      connected: false,
      signal: 0,
      rssi: 0,
      rxRateKbps: 0,
      txRateKbps: 0,
    );
  }
  final rssi = intOf(raw, 'rssi');
  return SignalSample(
    atMs: atMs,
    connected: true,
    signal: await wifiQualityFromRssi(rssi: rssi),
    rssi: rssi,
    rxRateKbps: intOf(raw, 'rxMbps') * 1000,
    txRateKbps: intOf(raw, 'txMbps') * 1000,
  );
}

/// A network the system remembers. Android does not hand out its key, so
/// there is none to show and no code to make of it.
SavedProfile profileFrom(Map<Object?, Object?> raw) {
  final open = boolOf(raw, 'open');
  return SavedProfile(
    ssid: textOf(raw, 'ssid'),
    auth: textOf(raw, 'auth'),
    cipher: '',
    open: open,
    hidden: boolOf(raw, 'hidden'),
    key: null,
    qrPayload: null,
  );
}
