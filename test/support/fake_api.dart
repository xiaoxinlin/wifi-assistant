import 'dart:async';
import 'dart:typed_data';

import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';

/// In-memory stand-in for the Rust core. Scan events are scripted per scan;
/// a `null` script keeps the stream open until [releaseScan].
class FakeApi extends RustLibApi {
  /// Events of the next scan, in order; `null` leaves the stream pending.
  List<LanEvent>? nextScan = [];

  final heldScans = <StreamController<LanEvent>>[];
  final calls = <String>[];
  List<NetInterface> interfaces = [];
  List<KnownDevice> known = [];

  /// Null means the adapter is not connected.
  WifiConnection? connection;
  ScanResult? scanResult;

  /// Thrown by the next scan instead of returning a result.
  Object? scanError;
  List<SavedProfile> profiles = [];

  /// Signal samples delivered to whoever listens.
  final samples = StreamController<SignalSample>.broadcast();

  void emit(LanEvent event) {
    for (final scan in heldScans) {
      scan.add(event);
    }
  }

  void releaseScan() {
    for (final scan in heldScans) {
      unawaited(scan.close());
    }
    heldScans.clear();
  }

  @override
  Future<String> crateApiVersion() async => 'wifi_core 0.0.0-test';

  @override
  Future<void> crateApiCoreInit({required String dataDir}) async {}

  @override
  Future<PlatformCaps> crateApiPlatformCaps() async => const PlatformCaps(
    os: 'android',
    wifiNative: false,
    rawIcmp: false,
    savedProfiles: false,
    tray: false,
  );

  @override
  Future<DeviceMeta> crateApiModelDeviceMetaDefault() async =>
      const DeviceMeta(alias: '', icon: '', group: '', known: false, note: '');

  @override
  Future<DeviceType> crateApiModelDeviceTypeDefault() async =>
      DeviceType.unknown;

  @override
  Future<KnownDevice> crateApiModelKnownDeviceDefault() async => KnownDevice(
    id: '',
    meta: const DeviceMeta(
      alias: '',
      icon: '',
      group: '',
      known: false,
      note: '',
    ),
    ipv4: '',
    deviceType: 'unknown',
    firstSeenMs: BigInt.zero,
    lastSeenMs: BigInt.zero,
  );

  @override
  Future<WifiConnection> crateApiWifiWifiConnection() async =>
      connection ?? (throw 'Wi-Fi 没有连接到网络');

  @override
  Future<ScanResult> crateApiWifiWifiScan() async {
    calls.add('wifi-scan');
    if (scanError case final error?) throw error;
    return scanResult ??
        ScanResult(networks: [], plans: [], durationMs: BigInt.zero);
  }

  @override
  Future<List<SavedProfile>> crateApiWifiWifiSavedProfiles() async => profiles;

  @override
  Stream<SignalSample> crateApiWifiWifiSignalStream() {
    calls.add('wifi-signal');
    return samples.stream;
  }

  @override
  Future<void> crateApiWifiWifiSignalStop() async =>
      calls.add('wifi-signal-stop');

  @override
  Future<void> crateApiLanLanCancel() async => calls.add('cancel');

  @override
  Future<List<NetInterface>> crateApiLanLanInterfaces() async => interfaces;

  @override
  Stream<LanEvent> crateApiLanLanScan() {
    calls.add('scan');
    final script = nextScan;
    if (script == null) {
      final controller = StreamController<LanEvent>();
      heldScans.add(controller);
      return controller.stream;
    }
    nextScan = [];
    return Stream.fromIterable(script);
  }

  @override
  Future<List<KnownDevice>> crateApiStoreStoreKnownDevices() async =>
      List.of(known);

  @override
  Future<void> crateApiStoreStoreForgetDevice({required String id}) async {
    known.removeWhere((d) => d.id == id);
  }

  @override
  Future<void> crateApiStoreStoreSetDeviceMeta({
    required String id,
    required DeviceMeta meta,
  }) async {
    final index = known.indexWhere((d) => d.id == id);
    if (index < 0) {
      known.add(
        KnownDevice(
          id: id,
          meta: meta,
          ipv4: '',
          deviceType: 'unknown',
          firstSeenMs: BigInt.zero,
          lastSeenMs: BigInt.zero,
        ),
      );
      return;
    }
    final record = known[index];
    known[index] = KnownDevice(
      id: record.id,
      meta: meta,
      ipv4: record.ipv4,
      mac: record.mac,
      hostname: record.hostname,
      vendor: record.vendor,
      deviceType: record.deviceType,
      firstSeenMs: record.firstSeenMs,
      lastSeenMs: record.lastSeenMs,
    );
  }
}

/// A device as a sweep reports it.
LanDevice lanDevice(
  String ip, {
  String? mac,
  String? vendor,
  String? hostname,
  bool self = false,
  bool gateway = false,
  int? rttMs,
  String via = 'icmp',
  DeviceType type = DeviceType.unknown,
}) => LanDevice(
  id: mac ?? 'ip:$ip',
  ipv4: ip,
  mac: mac,
  macRandomized: false,
  vendor: vendor,
  hostname: hostname,
  model: null,
  deviceType: type,
  services: [],
  openPorts: Uint16List(0),
  rttMs: rttMs,
  isSelf: self,
  isGateway: gateway,
  via: via,
  seenAtMs: BigInt.from(1000),
);

/// A device as the store remembers it.
KnownDevice knownDevice(
  String id, {
  required String ip,
  String? mac,
  String? vendor,
  String? hostname,
  DeviceType type = DeviceType.unknown,
  String alias = '',
  bool known = false,
  int lastSeenMs = 1000,
}) => KnownDevice(
  id: id,
  meta: DeviceMeta(alias: alias, icon: '', group: '', known: known, note: ''),
  ipv4: ip,
  mac: mac,
  hostname: hostname,
  vendor: vendor,
  deviceType: switch (type) {
    DeviceType.unknown => 'unknown',
    DeviceType.router => 'router',
    DeviceType.phone => 'phone',
    DeviceType.computer => 'computer',
    DeviceType.tv => 'tv',
    DeviceType.speaker => 'speaker',
    DeviceType.printer => 'printer',
    DeviceType.camera => 'camera',
    DeviceType.nas => 'nas',
    DeviceType.console => 'console',
    DeviceType.ioT => 'iot',
  },
  firstSeenMs: BigInt.from(500),
  lastSeenMs: BigInt.from(lastSeenMs),
);

LanEvent started(int total) =>
    LanEvent(kind: LanEventKind.started, total: total, done: 0);

LanEvent found(LanDevice device) =>
    LanEvent(kind: LanEventKind.device, total: 254, done: 254, device: device);

ScanSummary summaryOf(int foundCount) => ScanSummary(
  interface_: 'WLAN',
  subnet: '192.168.1.0/24',
  scanned: 254,
  found: foundCount,
  durationMs: BigInt.from(1900),
);

LanEvent finished(int foundCount) => LanEvent(
  kind: LanEventKind.finished,
  total: 254,
  done: 254,
  summary: summaryOf(foundCount),
);

LanEvent failed(String message) =>
    LanEvent(kind: LanEventKind.failed, total: 0, done: 0, message: message);

/// A connection to a Wi-Fi 6 router on channel 153.
WifiConnection wifiConnectionFixture({
  String ssid = 'xiaonan',
  int signal = 82,
}) => WifiConnection(
  interfaceName: 'Intel(R) Wi-Fi 6 AX201 160MHz',
  ssid: ssid,
  bssid: '74:05:A5:D7:91:EE',
  signal: signal,
  rssi: signal ~/ 2 - 100,
  channel: 153,
  frequencyKhz: 5765000,
  band: '5G',
  phy: 'ax',
  rxRateKbps: 866700,
  txRateKbps: 780000,
  auth: 'WPA2-Personal',
  cipher: 'AES',
  profile: ssid,
);

/// One access point of a scan.
WlanNetwork ap(
  String ssid,
  int channel,
  int signal, {
  String band = '2.4G',
  String auth = 'WPA2-Personal',
  bool hasProfile = false,
}) => WlanNetwork(
  ssid: ssid,
  bssid: '',
  signal: signal,
  rssi: signal ~/ 2 - 100,
  channel: channel,
  frequencyKhz: 0,
  band: band,
  phy: 'n',
  auth: auth,
  cipher: 'AES',
  secured: auth != '开放',
  hasProfile: hasProfile,
);

ChannelPlan planOf(String band, Map<int, int> loads, int recommended) =>
    ChannelPlan(
      band: band,
      loads: [
        for (final MapEntry(key: channel, value: load) in loads.entries)
          ChannelLoad(
            channel: channel,
            band: band,
            networks: load > 0 ? 1 : 0,
            load: load,
          ),
      ],
      recommended: recommended,
    );

SignalSample sampleOf(int atMs, int signal, {bool connected = true}) =>
    SignalSample(
      atMs: BigInt.from(atMs),
      connected: connected,
      signal: signal,
      rssi: signal ~/ 2 - 100,
      rxRateKbps: 866700,
      txRateKbps: 866700,
    );
