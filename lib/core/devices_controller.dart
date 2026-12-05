import 'dart:async';

import 'package:flutter/foundation.dart';

import '../src/rust/api/lan.dart';
import '../src/rust/api/model.dart';
import '../src/rust/api/store.dart';
import 'device_view.dart';
import 'errors.dart';

/// Drives the device list: runs sweeps, merges their events with the store,
/// and exposes the rows the UI shows.
class DevicesController extends ChangeNotifier {
  /// Devices of the last completed sweep, keyed by id.
  final Map<String, LanDevice> _online = {};

  /// Devices found by the sweep that is running now.
  Map<String, LanDevice> _sweep = {};

  final Map<String, KnownDevice> _records = {};
  List<NetInterface> _interfaces = const [];
  ScanSummary? _summary;
  DateTime? _finishedAt;
  DeviceFilter _filter = DeviceFilter.all;
  String? _error;
  bool _scanning = false;
  bool _loaded = false;
  int _done = 0;
  int _total = 0;

  /// Identifies the current run; events of an older run are ignored.
  int _run = 0;
  StreamSubscription<LanEvent>? _subscription;
  Completer<void>? _pending;

  List<NetInterface> get interfaces => _interfaces;

  /// The interface that owns the default route, else the first one.
  NetInterface? get primaryInterface =>
      _interfaces.where((n) => n.gateway != null).firstOrNull ??
      _interfaces.firstOrNull;

  ScanSummary? get summary => _summary;

  DateTime? get finishedAt => _finishedAt;

  bool get isScanning => _scanning;

  bool get isLoaded => _loaded;

  /// Addresses probed so far, and in total, during the ping phase.
  int get done => _done;

  int get total => _total;

  /// Why the last sweep stopped early, until dismissed.
  String? get error => _error;

  DeviceFilter get filter => _filter;

  /// Reads the stored devices and the network list. Run once the core is up.
  Future<void> load() async {
    final records = await storeKnownDevices();
    _records
      ..clear()
      ..addAll({for (final r in records) r.id: r});
    _interfaces = await lanInterfaces();
    _loaded = true;
    notifyListeners();
  }

  void setFilter(DeviceFilter filter) {
    if (filter == _filter) return;
    _filter = filter;
    notifyListeners();
  }

  void dismissError() {
    if (_error == null) return;
    _error = null;
    notifyListeners();
  }

  /// Every device, online and remembered, keyed by id. Entries the store has
  /// for devices that were never seen are left out.
  Map<String, DeviceView> get views => {
    for (final MapEntry(key: id, value: record) in _records.entries)
      if (record.ipv4.isNotEmpty)
        id: DeviceView(id: id, online: false, record: record),
    for (final d in _online.values)
      d.id: DeviceView(
        id: d.id,
        online: true,
        device: d,
        record: _records[d.id],
      ),
    for (final d in _sweep.values)
      d.id: DeviceView(
        id: d.id,
        online: true,
        device: d,
        record: _records[d.id],
      ),
  };

  DeviceView? viewOf(String id) => views[id];

  /// Rows to show under the current filter, in list order.
  List<DeviceView> get visible =>
      views.values.where((v) => matchesFilter(v, _filter)).toList()
        ..sort(compareDevices);

  /// How many devices a chip would show, whatever the current filter is.
  int countOf(DeviceFilter filter) =>
      views.values.where((v) => matchesFilter(v, filter)).length;

  /// Starts a sweep and completes when it ends (finished, failed or
  /// cancelled). A no-op while one is already running.
  Future<void> scan() async {
    if (_scanning) return;
    // State first, so a caller sees the run the moment `scan` returns.
    final run = ++_run;
    final pending = Completer<void>();
    _pending = pending;
    _sweep = {};
    _error = null;
    _done = 0;
    _total = 0;
    _scanning = true;
    notifyListeners();
    await _subscription?.cancel();
    _subscription = null;
    try {
      _interfaces = await lanInterfaces();
    } catch (_) {
      // The sweep itself reports why the network is unusable.
    }
    if (run != _run) return pending.future;
    notifyListeners();
    _subscription = lanScan().listen(
      (event) => _onEvent(run, event),
      onError: (Object error) {
        if (run == _run) _fail(describeError(error));
      },
      onDone: () => _onDone(run),
      cancelOnError: true,
    );
    return pending.future;
  }

  /// Abandons the running sweep. What it found so far is dropped; the devices
  /// of the last completed sweep stay as they were.
  Future<void> cancel() async {
    if (!_scanning) return;
    _run++;
    _sweep = {};
    _finish();
    notifyListeners();
    await _subscription?.cancel();
    _subscription = null;
    await lanCancel();
  }

  void _onEvent(int run, LanEvent event) {
    if (run != _run) return;
    switch (event.kind) {
      case LanEventKind.started:
        _total = event.total;
      case LanEventKind.progress:
        _done = event.done;
      case LanEventKind.device:
        final device = event.device;
        if (device != null) _sweep[device.id] = device;
      case LanEventKind.finished:
        _summary = event.summary;
        _finishedAt = DateTime.now();
        _online
          ..clear()
          ..addAll(_sweep);
        _sweep = {};
        _finish();
        unawaited(_reloadRecords(run));
      case LanEventKind.failed:
        _fail(event.message ?? '扫描失败');
    }
    notifyListeners();
  }

  /// A stream that closes without a `finished` event (core gone) just ends
  /// the sweep; nothing new is known.
  void _onDone(int run) {
    if (run != _run) return;
    _subscription = null;
    _finish();
    notifyListeners();
  }

  void _finish() {
    _scanning = false;
    final pending = _pending;
    _pending = null;
    if (pending != null && !pending.isCompleted) pending.complete();
  }

  void _fail(String message) {
    _sweep = {};
    _error = message;
    _finish();
  }

  Future<void> _reloadRecords(int run) async {
    try {
      final records = await storeKnownDevices();
      if (run != _run) return;
      _records
        ..clear()
        ..addAll({for (final r in records) r.id: r});
      notifyListeners();
    } catch (_) {
      // Labels refresh again after the next sweep.
    }
  }

  /// Takes over what a sweep of the watch found, so the list follows the
  /// watch between manual scans (the two scan alike). Left alone while a
  /// manual scan is on: it is about to report its own result.
  void adoptSweep(ScanSummary summary, List<LanDevice> devices) {
    if (_scanning) return;
    _summary = summary;
    _finishedAt = DateTime.now();
    _online
      ..clear()
      ..addAll({for (final d in devices) d.id: d});
    _error = null;
    notifyListeners();
    unawaited(_reloadRecords(_run));
  }

  /// Stores the labels of a device and shows them at once.
  Future<void> setMeta(String id, DeviceMeta meta) async {
    await storeSetDeviceMeta(id: id, meta: meta);
    final record = _records[id];
    _records[id] = record == null
        ? KnownDevice(
            id: id,
            meta: meta,
            ipv4: '',
            deviceType: 'unknown',
            firstSeenMs: BigInt.zero,
            lastSeenMs: BigInt.zero,
          )
        : KnownDevice(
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
    notifyListeners();
  }

  /// Deletes the record and the labels of a device.
  Future<void> forget(String id) async {
    await storeForgetDevice(id: id);
    _records.remove(id);
    notifyListeners();
  }

  @override
  void dispose() {
    _run++;
    unawaited(_subscription?.cancel());
    super.dispose();
  }
}
