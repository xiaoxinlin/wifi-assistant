import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../platform/host_bridge.dart';
import '../src/rust/api/model.dart';
import '../src/rust/api/tray.dart';
import 'errors.dart';

/// The Windows runner reports on this channel; it has no methods to call.
const windowChannel = MethodChannel('wifi_assistant/window');

/// What the app asks of the machine it runs on: on Windows the tray icon
/// and the window; on Android the permissions, the notifications, the
/// service that keeps it running in the background, and the settings pages
/// the user is sent to.
///
/// With a tray icon the close button does not end the app but hides the
/// window; the icon's menu brings it back or quits. Without one (Android, or
/// when the icon could not be created) the window closes as any other app's.
class HostController extends ChangeNotifier {
  HostController({HostBridge? bridge}) : _bridge = bridge ?? const NoopBridge();

  final HostBridge _bridge;

  /// The reasons the app is being kept running in the background; the
  /// platform service runs while there is any.
  final Set<String> _kept = {};

  /// Whether the Kotlin platform layer answers (Android).
  bool get isAndroid => _bridge.isAndroid;

  /// The icon is in place: the window can be parked in the tray.
  bool get hasTray => _trayReady;

  /// The window was closed into the tray and not brought back yet.
  bool get isHidden => _hidden;

  /// Why the tray icon could not be created, when it could not.
  String? get error => _error;

  /// Runs before the app ends, e.g. to stop background work.
  Future<void> Function()? onBeforeExit;

  bool _trayReady = false;

  /// The runner hides the window on close at the moment.
  bool _parked = false;
  bool _hidden = false;
  bool _hintShown = false;
  String? _error;
  StreamSubscription<TrayEvent>? _events;

  /// Shows the tray icon when the platform has one, and starts listening for
  /// what the user does on it. Run once the core is up.
  Future<void> start({required bool traySupported}) async {
    if (!traySupported || _trayReady || _events != null) return;
    try {
      await trayCreate();
      await windowChannel.invokeMethod<void>('setCloseToTray', true);
      _parked = true;
      windowChannel.setMethodCallHandler(_onWindowCall);
      _listen();
      _trayReady = true;
      _error = null;
    } catch (e) {
      unawaited(_events?.cancel());
      _events = null;
      _trayReady = false;
      _error = describeError(e);
    }
    notifyListeners();
  }

  void _listen() {
    _events = trayEvents().listen(
      _onTrayEvent,
      onError: (Object error) => _loseEvents(),
      onDone: _loseEvents,
      cancelOnError: true,
    );
  }

  /// The stream only ends with the icon or the core; clicks then do nothing.
  void _loseEvents() {
    unawaited(_events?.cancel());
    _events = null;
  }

  Future<void> _onWindowCall(MethodCall call) async {
    if (call.method != 'hidden') return;
    _hidden = true;
    notifyListeners();
    // Say once where the window went, so a first close is not mistaken for
    // the app having ended.
    if (!_hintShown) {
      _hintShown = true;
      await notify(title: 'WiFi 助手仍在后台运行', body: '单击托盘图标打开窗口，右键可以选择退出。');
    }
  }

  /// Tells the user something: a balloon next to the tray icon where there
  /// is one, a system notification on Android, nothing elsewhere.
  Future<void> notify({
    required String title,
    required String body,
    bool warning = false,
  }) async {
    if (_trayReady) {
      try {
        await trayNotify(title: title, body: body, warning: warning);
      } catch (e) {
        _error = describeError(e);
        notifyListeners();
      }
      return;
    }
    if (!_bridge.isAndroid) return;
    try {
      await _bridge.notify(title: title, body: body);
    } catch (e) {
      _error = describeError(e);
      notifyListeners();
    }
  }

  /// What the user has let the app do so far.
  Future<Permissions> permissions() => _bridge.permissions();

  /// Asks for whatever is missing and reports the state after the answer.
  Future<Permissions> requestPermissions() => _bridge.requestPermissions();

  Future<bool> openAppSettings() => _bridge.openAppSettings();

  Future<bool> openLocationSettings() => _bridge.openLocationSettings();

  Future<bool> openWifiSettings() => _bridge.openWifiSettings();

  /// Whether the system lets the app keep running when the device dozes.
  Future<bool> isIgnoringBatteryOptimizations() =>
      _bridge.isIgnoringBatteryOptimizations();

  /// Asks the user to allow just that.
  Future<bool> requestIgnoreBatteryOptimizations() =>
      _bridge.requestIgnoreBatteryOptimizations();

  /// Asks the host to keep the app running while it is in the background,
  /// for as long as `reason` stands: Android freezes a plain backgrounded
  /// app, which would stop the watch and the share page.
  Future<void> keepRunning(String reason) async {
    if (!_kept.add(reason) || _kept.length > 1) return;
    await _through(_bridge.startWatch);
  }

  /// Takes `reason` back; the host lets go once no reason is left.
  Future<void> doneKeeping(String reason) async {
    if (!_kept.remove(reason) || _kept.isNotEmpty) return;
    await _through(_bridge.stopWatch);
  }

  /// Leaves the screen without ending the app; on Android the back button
  /// does this while something is running in the background.
  Future<void> moveToBackground() => _through(_bridge.moveToBackground);

  Future<void> _through(Future<void> Function() call) async {
    try {
      await call();
    } catch (e) {
      _error = describeError(e);
      notifyListeners();
    }
  }

  void _onTrayEvent(TrayEvent event) {
    switch (event) {
      case TrayEvent.showRequested:
        unawaited(show());
      case TrayEvent.quitRequested:
        unawaited(quit());
    }
  }

  /// Parks the window in the tray; the app keeps running there.
  Future<void> hide() async {
    if (!_trayReady) return;
    await windowHide();
    _hidden = true;
    notifyListeners();
  }

  /// Brings the window back.
  Future<void> show() async {
    await windowShow();
    _hidden = false;
    notifyListeners();
  }

  /// Ends the app: first what [onBeforeExit] asks for, then the window.
  Future<void> quit() => exit();

  /// Closes the window for good, bypassing "close = hide".
  Future<void> exit() async {
    final before = onBeforeExit;
    if (before != null) await before();
    _loseEvents();
    _trayReady = false;
    try {
      // Closing must end the app again, not park the window in the tray.
      if (_parked) {
        _parked = false;
        await windowChannel.invokeMethod<void>('setCloseToTray', false);
      }
      await trayRemove();
      await windowClose();
    } catch (e) {
      _error = describeError(e);
      notifyListeners();
    }
  }

  @override
  void dispose() {
    unawaited(_events?.cancel());
    super.dispose();
  }
}
