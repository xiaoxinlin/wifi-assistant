import 'dart:async';

import 'package:flutter/foundation.dart';

import 'errors.dart';

/// One run of a streaming tool: whether it is going, how it ended, and why
/// it failed if it did.
///
/// A run ends when the core closes its stream: after the last event, after
/// a failure, or after [stop] asked for it. The core is always the one to
/// end the stream, so a run ends in one place only.
class ToolRun extends ChangeNotifier {
  StreamSubscription<Object?>? _subscription;
  Future<void> Function() _stopCore = () async {};
  bool _running = false;
  bool _stopped = false;
  bool _disposed = false;
  String? _error;

  bool get isRunning => _running;

  /// True after the user ended the last run before it finished by itself.
  bool get isStopped => _stopped;

  /// Why the last run failed; null when it did not.
  String? get error => _error;

  /// Starts a run: every event of [stream] reaches [onEvent] until the
  /// core ends the stream. [stop] tells the core to end it.
  void listen<T>(
    Stream<T> stream, {
    required Future<void> Function() stop,
    required void Function(T event) onEvent,
  }) {
    unawaited(_subscription?.cancel());
    _stopCore = stop;
    begin();
    _subscription = stream.listen(
      onEvent,
      onError: (Object e) {
        _error = describeError(e);
        _end();
      },
      onDone: _end,
    );
  }

  /// Marks a run as started, for a tool that answers with one value
  /// instead of a stream.
  @protected
  void begin() {
    _running = true;
    _stopped = false;
    _error = null;
    changed();
  }

  /// Ends a run started with [begin]; [message] says why it failed.
  @protected
  void finish([String? message]) {
    _running = false;
    _error = message;
    changed();
  }

  /// Ends a run that never reached the core, because the input is not
  /// worth sending.
  void fail(String message) {
    _stopped = false;
    finish(message);
  }

  /// Asks the core to end the run; it then closes the stream.
  Future<void> stop() async {
    if (!_running) return;
    _stopped = true;
    changed();
    await _stopCore();
  }

  /// Tells the UI something changed; silent once this is disposed.
  @protected
  void changed() {
    if (!_disposed) notifyListeners();
  }

  void _end() {
    _running = false;
    changed();
  }

  @override
  void dispose() {
    _disposed = true;
    unawaited(_subscription?.cancel());
    // The core may be gone already (the app is closing), and nothing is
    // left to report to anyway.
    try {
      unawaited(_stopCore().catchError((_) {}));
    } catch (_) {
      // Already gone.
    }
    super.dispose();
  }
}
