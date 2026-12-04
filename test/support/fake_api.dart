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
