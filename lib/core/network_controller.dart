import 'dart:async';

import 'package:flutter/foundation.dart';

import '../src/rust/api/model.dart';
import '../src/rust/api/wifi.dart';
import 'errors.dart';

/// Drives the Wi-Fi page: the current connection with its signal history,
/// the scan of surrounding networks, and the saved profiles.
class NetworkController extends ChangeNotifier {
  /// Seconds of signal history the curve keeps.
  static const maxSamples = 180;

  WifiConnection? _connection;
  String? _connectionError;
  final List<SignalSample> _samples = [];
  bool _sampling = false;
  StreamSubscription<SignalSample>? _subscription;
  ScanResult? _scan;
  bool _scanning = false;
  String? _scanError;
  List<SavedProfile> _profiles = const [];
  String? _profilesError;
  bool _profilesLoaded = false;

  /// Null while the adapter is not connected; see [connectionError].
  WifiConnection? get connection => _connection;

  String? get connectionError => _connectionError;

  /// Oldest first; at most [maxSamples] entries.
  List<SignalSample> get samples => List.unmodifiable(_samples);

  /// True while the signal is being recorded once a second.
  bool get isSampling => _sampling;

  ScanResult? get scanResult => _scan;

  bool get isScanning => _scanning;

  String? get scanError => _scanError;

  List<SavedProfile> get profiles => _profiles;

  String? get profilesError => _profilesError;

  bool get isLoaded => _profilesLoaded;

  /// Reads the connection and the saved profiles once; the scan waits for
  /// the user to ask for it.
  Future<void> load() async {
    await refreshConnection();
    await loadProfiles();
  }

  Future<void> refreshConnection() async {
    try {
      _connection = await wifiConnection();
      _connectionError = null;
    } catch (e) {
      _connection = null;
      _connectionError = describeError(e);
    }
    notifyListeners();
  }

  /// Starts recording the signal once a second.
  Future<void> startSampling() async {
    if (_sampling) return;
    _sampling = true;
    notifyListeners();
    await _subscription?.cancel();
    _subscription = wifiSignalStream().listen(
      _onSample,
      onError: (Object e) {
        _sampling = false;
        _connectionError = describeError(e);
        notifyListeners();
      },
      onDone: () {
        _sampling = false;
        notifyListeners();
      },
    );
  }

  /// Stops the recording and tells the core to stop sampling. The core is
  /// told first, so it stops at once whatever the subscription does.
  Future<void> stopSampling() async {
    _sampling = false;
    final stopped = wifiSignalStop();
    await _subscription?.cancel();
    _subscription = null;
    await stopped;
    notifyListeners();
  }

  void _onSample(SignalSample sample) {
    _samples.add(sample);
    if (_samples.length > maxSamples) {
      _samples.removeRange(0, _samples.length - maxSamples);
    }
    // The card follows the live numbers, and picks up a network change.
    if (sample.connected != (_connection != null)) {
      unawaited(refreshConnection());
    } else {
      notifyListeners();
    }
  }

  /// Looks for the surrounding networks; takes a few seconds.
  Future<void> scan() async {
    if (_scanning) return;
    _scanning = true;
    _scanError = null;
    notifyListeners();
    try {
      _scan = await wifiScan();
    } catch (e) {
      _scanError = describeError(e);
    }
    _scanning = false;
    notifyListeners();
  }

  Future<void> loadProfiles() async {
    try {
      _profiles = await wifiSavedProfiles();
      _profilesError = null;
    } catch (e) {
      _profiles = const [];
      _profilesError = describeError(e);
    }
    _profilesLoaded = true;
    notifyListeners();
  }

  @override
  void dispose() {
    unawaited(_subscription?.cancel());
    unawaited(_stopCore());
    super.dispose();
  }

  /// Tells the core to stop sampling. The core may already be gone (the app
  /// is shutting down), and nothing can be reported at that point anyway.
  Future<void> _stopCore() async {
    try {
      await wifiSignalStop();
    } catch (_) {
      // Already stopped.
    }
  }
}
