import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';

import '../platform/host_bridge.dart';
import '../src/rust/api.dart';
import '../src/rust/api/model.dart';
import '../src/rust/frb_generated.dart';

enum BootstrapState { loading, ready, failed }

/// Owns the Rust runtime: one initialization at startup, then the platform
/// capabilities every page consults before offering a feature.
class AppRuntime extends ChangeNotifier {
  AppRuntime({
    Future<Directory> Function()? dataDirProvider,
    HostBridge? bridge,
  }) : _dataDirProvider = dataDirProvider ?? getApplicationSupportDirectory,
       _bridge = bridge ?? defaultHostBridge();

  final Future<Directory> Function() _dataDirProvider;

  /// What the host provides besides the core: on Android the Wi-Fi facts,
  /// the permissions and the service that keeps the app running.
  final HostBridge _bridge;

  HostBridge get bridge => _bridge;

  BootstrapState _state = BootstrapState.loading;
  String? _error;
  String _coreVersion = '';
  PlatformCaps? _caps;

  BootstrapState get state => _state;

  /// Failure text when [state] is [BootstrapState.failed], otherwise `null`.
  String? get error => _error;

  /// Version string reported by the Rust core, e.g. `wifi_core 0.1.0`.
  String get coreVersion => _coreVersion;

  /// Null until the core is up.
  PlatformCaps? get caps => _caps;

  bool get isReady => _state == BootstrapState.ready;

  /// Starts (or restarts after a failure) the Rust core. Safe to call again
  /// once ready; the second call is a no-op.
  Future<void> start() async {
    if (_state == BootstrapState.ready) return;
    _state = BootstrapState.loading;
    _error = null;
    notifyListeners();
    try {
      // A test harness may have put the bridge into mock mode already.
      if (!RustLib.instance.initialized) await RustLib.init();
      final dir = await _dataDirProvider();
      await coreInit(dataDir: dir.path);
      _coreVersion = await version();
      _caps = await platformCaps();
      await tellDns();
      _state = BootstrapState.ready;
    } catch (e, stack) {
      _error = e.toString();
      _state = BootstrapState.failed;
      debugPrint('Rust core failed to start: $e\n$stack');
    }
    notifyListeners();
  }

  /// Tells the core which DNS servers the active network uses, where the
  /// system does not let it read them for itself. Said again whenever the
  /// network changes, through [networkChanged].
  Future<void> tellDns() async {
    final servers = await _bridge.dnsServers();
    if (servers.isNotEmpty) await coreSetDns(servers: servers);
  }

  /// The network the device is on may have changed: what depends on it is
  /// read again.
  Future<void> networkChanged() async {
    try {
      await tellDns();
    } catch (e) {
      debugPrint('The DNS servers could not be read again: $e');
    }
  }
}
