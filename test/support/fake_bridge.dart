import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:wifi_assistant/platform/host_bridge.dart';

/// In-memory stand-in for the Kotlin layer. What the Wi-Fi side answers is
/// set per test; a refusal comes back the way the platform channel carries
/// it, with its code.
class FakeBridge implements HostBridge {
  FakeBridge({bool android = true}) : isAndroid = android;

  @override
  final bool isAndroid;

  /// Every method asked for, in order.
  final calls = <String>[];

  /// What `permissions` reports; `requestPermissions` answers [afterAsking].
  Permissions granted = const Permissions(
    location: PermissionState.notAsked,
    notifications: PermissionState.notAsked,
    storage: PermissionState.granted,
  );
  Permissions afterAsking = Permissions.granted;

  /// Thrown by the next call of the method, instead of answering.
  final failures = <String, PlatformException>{};

  /// Null when the adapter is on no network.
  Map<Object?, Object?>? link;
  List<Map<Object?, Object?>> remembered = [];
  ({List<Map<Object?, Object?>> networks, bool fresh}) around = (
    networks: const [],
    fresh: true,
  );

  /// What was last asked to be joined.
  ({String ssid, String password, bool hidden})? joined;

  List<String> servers = [];
  String? picture;
  List<String> files = [];

  /// What `publishDownload` answers.
  String? published = '下载/name';

  /// Set to make `publishDownload` throw.
  Object? publishFailure;

  final readings = StreamController<Map<Object?, Object?>>.broadcast();
  final changes = StreamController<void>.broadcast();

  /// Sent while the bridge is Android; a tray carries them elsewhere.
  final notes = <({String title, String body})>[];

  void _asked(String method) {
    calls.add(method);
    final failure = failures.remove(method);
    if (failure != null) throw failure;
  }

  @override
  Future<Permissions> permissions() async {
    _asked('permissions');
    return granted;
  }

  @override
  Future<Permissions> requestPermissions() async {
    _asked('requestPermissions');
    granted = afterAsking;
    return granted;
  }

  @override
  Future<bool> openAppSettings() async {
    _asked('openAppSettings');
    return true;
  }

  @override
  Future<bool> openLocationSettings() async {
    _asked('openLocationSettings');
    return true;
  }

  @override
  Future<bool> openWifiSettings() async {
    _asked('openWifiSettings');
    return true;
  }

  @override
  Future<Map<Object?, Object?>?> connection() async {
    _asked('connection');
    return link;
  }

  @override
  Future<List<Map<Object?, Object?>>> savedNetworks() async {
    _asked('savedNetworks');
    return remembered;
  }

  @override
  Future<({List<Map<Object?, Object?>> networks, bool fresh})> scan() async {
    _asked('scan');
    return around;
  }

  @override
  Future<void> join({
    required String ssid,
    required String password,
    required bool hidden,
  }) async {
    _asked('join');
    joined = (ssid: ssid, password: password, hidden: hidden);
  }

  @override
  Stream<Map<Object?, Object?>> signal() {
    _asked('signal');
    return readings.stream;
  }

  @override
  Stream<void> networkChanges() => changes.stream;

  @override
  Future<List<String>> dnsServers() async {
    _asked('dnsServers');
    return servers;
  }

  @override
  Future<String?> pickImage() async {
    _asked('pickImage');
    return picture;
  }

  @override
  Future<List<String>> pickFiles() async {
    _asked('pickFiles');
    // Reading a big file in takes a moment.
    if (pickGate case final gate?) await gate.future;
    return files;
  }

  /// While set, `pickFiles` waits for it.
  Completer<void>? pickGate;

  /// The app's own folder; null when the device has none.
  Directory? downloads = Directory.systemTemp;

  @override
  Future<Directory?> downloadsDirectory() async {
    _asked('downloadsDirectory');
    return downloads;
  }

  @override
  Future<String?> publishDownload(String name) async {
    _asked('publishDownload');
    if (publishFailure case final failure?) throw failure;
    return published == null ? null : '$published'.replaceAll('name', name);
  }

  @override
  Future<void> notify({required String title, required String body}) async {
    _asked('notify');
    notes.add((title: title, body: body));
  }

  @override
  Future<void> startWatch() async => _asked('startWatch');

  @override
  Future<void> stopWatch() async => _asked('stopWatch');

  @override
  Future<void> moveToBackground() async => _asked('moveToBackground');

  @override
  Future<bool> isIgnoringBatteryOptimizations() async {
    _asked('batteryIgnored');
    return batteryUnrestricted;
  }

  bool batteryUnrestricted = true;

  @override
  Future<bool> requestIgnoreBatteryOptimizations() async {
    _asked('requestIgnoreBatteryOptimizations');
    batteryUnrestricted = true;
    return true;
  }

  /// The calls that kept the app alive, in order.
  List<String> get keeping =>
      calls.where((c) => c == 'startWatch' || c == 'stopWatch').toList();

  void close() {
    unawaited(readings.close());
    unawaited(changes.close());
  }
}
