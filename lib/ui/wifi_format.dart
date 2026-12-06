import 'package:material_ui/material_ui.dart';

import '../src/rust/api/model.dart';

/// Bit rate in kbit/s as people read it: "866.7 Mbps", "1.2 Gbps".
String rateLabel(int kbps) {
  if (kbps >= 1_000_000) return '${_trim(kbps / 1_000_000)} Gbps';
  if (kbps >= 1_000) return '${_trim(kbps / 1_000)} Mbps';
  return '$kbps Kbps';
}

String _trim(double value) =>
    value.toStringAsFixed(1).replaceFirst(RegExp(r'\.0$'), '');

String signalWord(int signal) => switch (signal) {
  >= 70 => '极好',
  >= 50 => '良好',
  >= 30 => '一般',
  _ => '较弱',
};

/// Green while the signal is comfortable, amber when it is getting weak,
/// red when it hurts.
Color signalColor(ColorScheme scheme, int signal) => switch (signal) {
  >= 60 => const Color(0xFF2E9E5B),
  >= 35 => const Color(0xFFE0952B),
  _ => scheme.error,
};

String bandLabel(String band) => switch (band) {
  '2.4G' => '2.4 GHz',
  '5G' => '5 GHz',
  '6G' => '6 GHz',
  _ => band,
};

/// PHY name as the standard spells it: "ac" -> "802.11ac".
String phyLabel(String phy) => phy.isEmpty ? '未知' : '802.11$phy';

/// How a join QR code spells its security, in words.
String authLabel(String auth) => switch (auth.toLowerCase()) {
  'nopass' || 'open' => '开放网络',
  'wep' || 'sharedkey' => 'WEP',
  'sae' || 'wpa3' => 'WPA3',
  'wpa2' => 'WPA2',
  'owe' => 'OWE',
  'wpa' || 'psk' => 'WPA/WPA2',
  _ => auth,
};

/// "5 GHz · 信道 153 (5715 MHz)".
String channelLabel(WifiConnection connection) {
  final frequency = connection.frequencyKhz;
  final mhz = frequency > 0 ? ' (${(frequency / 1000).round()} MHz)' : '';
  return '${bandLabel(connection.band)} · 信道 ${connection.channel}$mhz';
}

/// Statistics of the recorded signal, over the connected samples only.
({int current, double average, int lowest}) signalStats(
  List<SignalSample> samples,
) {
  final connected = samples.where((s) => s.connected).toList();
  if (connected.isEmpty) return (current: 0, average: 0, lowest: 0);
  final sum = connected.fold<int>(0, (acc, s) => acc + s.signal);
  return (
    current: connected.last.signal,
    average: sum / connected.length,
    lowest: connected.map((s) => s.signal).reduce((a, b) => a < b ? a : b),
  );
}
