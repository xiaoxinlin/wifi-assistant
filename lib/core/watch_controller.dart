import 'dart:async';

import 'package:flutter/foundation.dart';

import '../src/rust/api/model.dart';
import '../src/rust/api/watch.dart';
import 'errors.dart';

/// The background watch: its settings, how the sweeps go, and the changes the
/// user is to be told about.
///
/// The core decides what a sweep found and what is worth a notification (the
/// settings, and whether a device is muted); this class stores the settings,
/// starts and stops the core's loop, and forwards the notices.
class WatchController extends ChangeNotifier {
  WatchController({this.onStarted, this.onStopped});

  /// Runs whenever the watch is up: the host is asked to keep the app
  /// running while it is in the background.
  final Future<void> Function()? onStarted;

  /// Runs whenever the watch is down, whether by `stop` or by the core
  /// ending the stream: the host may let go.
  final Future<void> Function()? onStopped;
  WatchSettings _settings = WatchSettings(
    enabled: false,
    intervalSecs: BigInt.from(60),
    notifyNew: true,
    notifyState: true,
  );
  bool _loaded = false;
  bool _running = false;
  int _sweeps = 0;
  int _online = 0;
  DateTime? _lastSweepAt;
  WatchSweep? _sweep;
  int _sweepSerial = 0;
  String? _error;

  /// Identifies the current run; events of an older stream are ignored.
  int _run = 0;
  StreamSubscription<WatchEvent>? _subscription;
  final _notices = StreamController<PresenceEvent>.broadcast();

  WatchSettings get settings => _settings;

  /// False until the stored settings were read.
  bool get isLoaded => _loaded;

  bool get isRunning => _running;

  /// Sweeps finished since the watch started, and the devices the last one
  /// found.
  int get sweeps => _sweeps;
  int get online => _online;

  DateTime? get lastSweepAt => _lastSweepAt;

  /// What the latest sweep found; `null` until the first one.
  WatchSweep? get sweep => _sweep;

  /// Why the watch is not running although it should, until it is restarted.
  String? get error => _error;

  /// The changes worth a notification, as the sweeps report them.
  Stream<PresenceEvent> get notices => _notices.stream;

  /// Reads the stored settings and starts the watch when it was left on.
  Future<void> load() async {
    try {
      _settings = await watchSettings();
      _loaded = true;
      _error = null;
      notifyListeners();
      if (_settings.enabled) await start();
    } catch (e) {
      _error = describeError(e);
      notifyListeners();
    }
  }

  /// Starts the watch; a no-op while it is running.
  Future<void> start() async {
    if (_running) return;
    _running = true;
    _error = null;
    final run = ++_run;
    _sweeps = 0;
    _online = 0;
    _lastSweepAt = null;
    _sweep = null;
    _subscription = watchStart().listen(
      (event) => _onEvent(run, event),
      onError: (Object error) {
        if (run == _run) _fail(describeError(error));
      },
      onDone: () => unawaited(_onDone(run)),
      cancelOnError: true,
    );
    notifyListeners();
    await _tell(onStarted);
  }

  /// Stops the watch. The sweep in progress is left to finish.
  Future<void> stop() async {
    if (!_running) return;
    ++_run;
    _running = false;
    final subscription = _subscription;
    _subscription = null;
    // Asked before anything is awaited, so a `start` that follows right
    // behind cannot have its own watch stopped by this call.
    final stopped = watchStop();
    notifyListeners();
    await subscription?.cancel();
    await stopped;
    await _tell(onStopped);
  }

  /// Tells the host; a host that does not answer is no reason to fail.
  Future<void> _tell(Future<void> Function()? hook) async {
    try {
      await hook?.call();
    } catch (_) {
      // The host reports its own failures.
    }
  }

  /// Stores changed settings and starts or stops the watch to match.
  Future<void> update(
    WatchSettings Function(WatchSettings current) change,
  ) async {
    final next = change(_settings);
    if (next == _settings) return;
    final previous = _settings;
    _settings = next;
    _error = null;
    notifyListeners();
    try {
      await watchSetSettings(settings: next);
      if (next.enabled) {
        await start();
      } else {
        await stop();
      }
    } catch (e) {
      // The core still has the old settings; show those again.
      _settings = previous;
      _error = describeError(e);
      notifyListeners();
    }
  }

  void _onEvent(int run, WatchEvent event) {
    if (run != _run) return;
    final change = event.change;
    if (change != null && event.notify) _notices.add(change);
    _sweeps = event.sweeps;
    _online = event.online;
    _lastSweepAt = DateTime.now();
    _sweep = WatchSweep(
      serial: ++_sweepSerial,
      summary: event.summary,
      devices: event.devices,
    );
    notifyListeners();
  }

  /// A stream that closes without being stopped (core gone) just ends the
  /// watch; the settings still say it should run, so the UI offers a restart.
  Future<void> _onDone(int run) async {
    if (run != _run) return;
    _run++;
    _running = false;
    _subscription = null;
    notifyListeners();
    await _tell(onStopped);
  }

  void _fail(String message) {
    _run++;
    _running = false;
    _subscription = null;
    _error = message;
    notifyListeners();
    unawaited(_tell(onStopped));
  }

  @override
  void dispose() {
    _run++;
    unawaited(_subscription?.cancel());
    unawaited(_notices.close());
    super.dispose();
  }
}

/// The result of one sweep of the watch. [serial] tells sweeps apart,
/// which the count alone cannot: it starts over with every watch.
class WatchSweep {
  WatchSweep({
    required this.serial,
    required this.summary,
    required this.devices,
  });

  final int serial;
  final ScanSummary summary;
  final List<LanDevice> devices;
}

/// The setters the generated class lacks.
extension WatchSettingsCopy on WatchSettings {
  WatchSettings copyWith({
    bool? enabled,
    int? intervalSecs,
    bool? notifyNew,
    bool? notifyState,
  }) => WatchSettings(
    enabled: enabled ?? this.enabled,
    intervalSecs: BigInt.from(intervalSecs ?? this.intervalSecs.toInt()),
    notifyNew: notifyNew ?? this.notifyNew,
    notifyState: notifyState ?? this.notifyState,
  );
}
