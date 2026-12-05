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

  /// Events of the next call of a tool stream, in order; a `null` script
  /// leaves the stream open until [closeTool]. Keyed by call name.
  final toolScripts = <String, List<Object>?>{};

  /// Tool streams that are still open, by call name.
  final heldTools = <String, StreamController<Object>>{};

  /// Thrown by the next call of the stream called by key, instead of
  /// starting it.
  final toolErrors = <String, Object>{};

  /// What the last calls of the tools were asked to do, by call name.
  final toolArgs = <String, Map<String, Object?>>{};

  /// Returned by the DNS lookup; thrown instead when it is an error.
  Object? dnsError;
  List<DnsResult> dnsResults = [];
  List<SpeedNode> speedNodes = [];

  /// Starts the stream of the tool called [name]: scripted, or held open.
  Stream<T> _tool<T>(String name, [Map<String, Object?>? args]) {
    calls.add(name);
    if (args != null) toolArgs[name] = args;
    final script = toolScripts.remove(name);
    final error = toolErrors.remove(name);
    if (error != null) return Stream<T>.error(error);
    if (script == null) {
      final controller = StreamController<Object>();
      heldTools[name] = controller;
      return controller.stream.cast<T>();
    }
    return Stream<Object>.fromIterable(script).cast<T>();
  }

  /// Sends an event to a tool stream that is still open.
  void emitTool(String name, Object event) => heldTools[name]?.add(event);

  /// Ends a tool stream the way the core does when a run is over.
  void closeTool(String name) {
    unawaited(heldTools.remove(name)?.close());
  }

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
  Future<PlatformCaps> crateApiPlatformCaps() async => PlatformCaps(
    os: 'android',
    wifiNative: false,
    rawIcmp: false,
    savedProfiles: false,
    tray: trayCap,
  );

  @override
  Future<DeviceMeta> crateApiModelDeviceMetaDefault() async => const DeviceMeta(
    alias: '',
    icon: '',
    group: '',
    known: false,
    note: '',
    muted: false,
  );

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
      muted: false,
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
  Stream<PingReply> crateApiToolsToolsPing({
    required String host,
    required int count,
  }) => _tool('tools-ping', {'host': host, 'count': count});

  @override
  Future<void> crateApiToolsToolsPingStop() async =>
      calls.add('tools-ping-stop');

  @override
  Stream<TraceHop> crateApiToolsToolsTraceroute({
    required String host,
    required int maxHops,
  }) => _tool('tools-trace', {'host': host, 'maxHops': maxHops});

  @override
  Future<void> crateApiToolsToolsTraceStop() async =>
      calls.add('tools-trace-stop');

  @override
  Stream<PortEvent> crateApiToolsToolsPortScan({
    required String host,
    required String ports,
  }) => _tool('tools-ports', {'host': host, 'ports': ports});

  @override
  Future<void> crateApiToolsToolsPortScanStop() async =>
      calls.add('tools-ports-stop');

  @override
  Future<List<DnsResult>> crateApiToolsToolsDnsQuery({
    required String name,
    required String rtype,
    required List<String> servers,
  }) async {
    calls.add('tools-dns');
    toolArgs['tools-dns'] = {'name': name, 'rtype': rtype, 'servers': servers};
    if (dnsError case final error?) throw error;
    return List.of(dnsResults);
  }

  @override
  Future<List<SpeedNode>> crateApiToolsToolsSpeedNodes() async {
    calls.add('tools-speed-nodes');
    return List.of(speedNodes);
  }

  @override
  Stream<SpeedEvent> crateApiToolsToolsSpeedTest({required int nodeIndex}) =>
      _tool('tools-speed', {'nodeIndex': nodeIndex});

  @override
  Future<void> crateApiToolsToolsSpeedStop() async =>
      calls.add('tools-speed-stop');

  @override
  Stream<DiagnoseEvent> crateApiToolsToolsDiagnose() => _tool('tools-diagnose');

  /// What the stored watch settings are.
  WatchSettings watchSettingsValue = WatchSettings(
    enabled: false,
    intervalSecs: BigInt.from(60),
    notifyNew: true,
    notifyState: true,
  );

  /// Thrown instead of storing the watch settings.
  Object? watchSaveError;

  /// The presence history the core would return, newest first.
  List<PresenceEvent> history = [];

  /// Thrown by the tray instead of creating the icon.
  Object? trayError;

  /// Whether the platform reports a tray.
  bool trayCap = false;

  @override
  Future<void> crateApiLanLanCancel() async => calls.add('cancel');

  @override
  Future<WatchSettings> crateApiWatchWatchSettings() async {
    calls.add('watch-settings');
    return watchSettingsValue;
  }

  @override
  Future<void> crateApiWatchWatchSetSettings({
    required WatchSettings settings,
  }) async {
    calls.add('watch-set-settings');
    if (watchSaveError case final error?) throw error;
    watchSettingsValue = settings;
  }

  @override
  Future<List<PresenceEvent>> crateApiWatchPresenceHistory({
    String? deviceId,
    required int limit,
  }) async {
    calls.add('presence-history');
    return [
      for (final event in history)
        if (deviceId == null || event.id == deviceId) event,
    ].take(limit).toList();
  }

  @override
  Stream<WatchEvent> crateApiWatchWatchStart() => _tool('watch-start');

  @override
  Future<void> crateApiWatchWatchStop() async => calls.add('watch-stop');

  @override
  Future<void> crateApiTrayTrayCreate() async {
    calls.add('tray-create');
    if (trayError case final error?) throw error;
  }

  @override
  Future<void> crateApiTrayTrayRemove() async => calls.add('tray-remove');

  @override
  Future<void> crateApiTrayTraySetTooltip({required String tooltip}) async =>
      calls.add('tray-set-tooltip');

  @override
  Future<void> crateApiTrayTrayNotify({
    required String title,
    required String body,
    required bool warning,
  }) async {
    calls.add('tray-notify');
    toolArgs['tray-notify'] = {
      'title': title,
      'body': body,
      'warning': warning,
    };
  }

  @override
  Stream<TrayEvent> crateApiTrayTrayEvents() => _tool('tray-events');

  @override
  Future<void> crateApiTrayWindowHide() async => calls.add('window-hide');

  @override
  Future<void> crateApiTrayWindowShow() async => calls.add('window-show');

  @override
  Future<void> crateApiTrayWindowClose() async => calls.add('window-close');

  @override
  Future<bool> crateApiTrayWindowVisible() async => false;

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
  meta: DeviceMeta(
    alias: alias,
    icon: '',
    group: '',
    known: known,
    note: '',
    muted: false,
  ),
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

/// One event of the watch stream: a sweep count and, optionally, a change.
WatchEvent watchEventOf(
  int sweeps, {
  int online = 3,
  PresenceEvent? change,
  bool notify = false,
  List<LanDevice> devices = const [],
}) => WatchEvent(
  change: change,
  sweeps: sweeps,
  online: online,
  summary: summaryOf(online),
  devices: devices,
  notify: notify,
);

/// One line of the presence history.
PresenceEvent presenceLine(
  String id,
  PresenceKind kind,
  DateTime at, {
  bool firstTime = false,
  String name = 'iphone',
  String ipv4 = '192.168.1.9',
}) => PresenceEvent(
  id: id,
  name: name,
  ipv4: ipv4,
  kind: kind,
  firstTime: firstTime,
  atMs: BigInt.from(at.millisecondsSinceEpoch),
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

/// One ping reply; [rttMs] null when none came back.
PingReply replyOf(int seq, int? rttMs, {int ttl = 64, PingStats? stats}) =>
    PingReply(
      seq: seq,
      atMs: BigInt.from(seq * 1000),
      rttMs: rttMs,
      ttl: ttl,
      address: '192.168.1.1',
      stats: stats,
    );

/// One traceroute hop with a single address.
TraceHop hopOf(int hop, String address, List<int?> rtts, {bool done = false}) =>
    TraceHop(
      hop: hop,
      addresses: [address],
      rttsMs: rtts,
      reached: done,
      done: done,
    );

/// A silent traceroute hop: nobody answered.
TraceHop silentHop(int hop, {bool done = false}) => TraceHop(
  hop: hop,
  addresses: [],
  rttsMs: [null, null, null],
  reached: false,
  done: done,
);

PortEvent portEvent(PortEventKind kind, int port, int scanned, int total) =>
    PortEvent(
      kind: kind,
      port: port,
      scanned: scanned,
      total: total,
      durationMs: BigInt.from(400),
    );

SpeedEvent speedEventOf(String phase, double mbps, double progress) =>
    SpeedEvent(phase: phase, mbps: mbps, progress: progress, result: null);

DiagnoseCheck checkOf(
  String id,
  String status, {
  String advice = '',
  String title = '',
}) => DiagnoseCheck(
  id: id,
  title: title.isEmpty ? id : title,
  status: status,
  detail: '$id 的详情',
  advice: advice,
);

DiagnoseEvent diagnoseDone(String summary) =>
    DiagnoseEvent(done: true, summary: summary);
