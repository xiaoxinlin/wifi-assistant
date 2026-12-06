import 'dart:async';

import 'package:flutter/foundation.dart';

import '../src/rust/api/model.dart';
import '../platform/wifi_source.dart';
import 'errors.dart';

/// Drives the Wi-Fi page: the current connection with its signal history,
/// the scan of surrounding networks, and the saved profiles.
class NetworkController extends ChangeNotifier {
  /// Seconds of signal history the curve keeps.
  static const maxSamples = 180;

  NetworkController({WifiSource? source})
    : _source = source ?? const RustWifiSource();

  final WifiSource _source;

  WifiConnection? _connection;
  String? _connectionError;

  /// Why the connection could not be told, when the user could change it.
  WifiUnavailable? _connectionProblem;
  final List<SignalSample> _samples = [];
  bool _sampling = false;
  StreamSubscription<SignalSample>? _subscription;
  ScanResult? _scan;
  bool _scanning = false;
  String? _scanError;
  WifiUnavailable? _scanProblem;

  /// Why the last scan is not quite what the user asked for, when it is not.
  String? _scanNote;
  List<SavedProfile> _profiles = const [];
  String? _profilesError;

  /// What the platform left out of [profiles]; `null` when nothing.
  String? _profilesNote;
  bool _profilesLoaded = false;

  /// Null while the adapter is not connected; see [connectionError].
  WifiConnection? get connection => _connection;

  String? get connectionError => _connectionError;

  /// The matter behind [connectionError] when the user could clear it: a
  /// permission to grant, a switch to turn on.
  WifiUnavailable? get connectionProblem => _connectionProblem;

  /// Oldest first; at most [maxSamples] entries.
  List<SignalSample> get samples => List.unmodifiable(_samples);

  /// True while the signal is being recorded once a second.
  bool get isSampling => _sampling;

  ScanResult? get scanResult => _scan;

  bool get isScanning => _scanning;

  String? get scanError => _scanError;

  /// The matter behind [scanError] when the user could clear it.
  WifiUnavailable? get scanProblem => _scanProblem;

  /// A remark on the last scan, such as that the system reused an older one.
  String? get scanNote => _scanNote;

  List<SavedProfile> get profiles => _profiles;

  String? get profilesError => _profilesError;

  /// What the platform left out of the saved networks, when it left out
  /// something the Windows page would show.
  String? get profilesNote => _profilesNote;

  bool get isLoaded => _profilesLoaded;

  /// Reads the connection and the saved profiles once; the scan waits for
  /// the user to ask for it.
  Future<void> load() async {
    await refreshConnection();
    await loadProfiles();
  }

  Future<void> refreshConnection() async {
    try {
      _connection = await _source.connection();
      _connectionError = null;
      _connectionProblem = null;
    } catch (e) {
      _connection = null;
      _connectionError = describeError(e);
      _connectionProblem = e is WifiUnavailable ? e : null;
    }
    notifyListeners();
  }

  /// The system says the network the device is on may have changed: the
  /// connection is read again.
  Future<void> networkChanged() => refreshConnection();

  /// Starts recording the signal once a second.
  Future<void> startSampling() async {
    if (_sampling) return;
    _sampling = true;
    notifyListeners();
    await _subscription?.cancel();
    _subscription = _source.signal().listen(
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
    final stopped = _source.stopSignal();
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
      final scan = await _source.scan();
      _scan = scan.result;
      _scanNote = scan.note;
      _scanError = null;
      _scanProblem = null;
    } catch (e) {
      _scanError = describeError(e);
      _scanProblem = e is WifiUnavailable ? e : null;
    }
    _scanning = false;
    notifyListeners();
  }

  Future<void> loadProfiles() async {
    try {
      final saved = await _source.savedProfiles();
      _profiles = saved.profiles;
      _profilesNote = saved.note;
      _profilesError = null;
    } catch (e) {
      _profiles = const [];
      _profilesNote = null;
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
      await _source.stopSignal();
    } catch (_) {
      // Already stopped.
    }
  }
}
