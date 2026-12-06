import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// Whether the user has let the app do something the system asks about.
enum PermissionState {
  /// Allowed.
  granted,

  /// Not asked yet.
  notAsked,

  /// Refused; asking again is allowed, and this time it says why.
  denied,

  /// Refused for good: the system will not ask again. Only the app's page
  /// in the settings can change it.
  neverAsk,
}

/// What the user has let the app do. Windows asks about none of it, so
/// every bridge there reports all of it granted.
@immutable
class Permissions {
  const Permissions({
    required this.location,
    required this.notifications,
    required this.storage,
  });

  /// Seeing which Wi-Fi the device is on and what is around it.
  final PermissionState location;

  /// Telling the user what the watch found.
  final PermissionState notifications;

  /// Putting received files into the shared Downloads folder (Android 9 and
  /// before; later systems hand out a folder of the app's own).
  final PermissionState storage;

  static const granted = Permissions(
    location: PermissionState.granted,
    notifications: PermissionState.granted,
    storage: PermissionState.granted,
  );

  /// Whether asking again can still change it.
  static bool canAsk(PermissionState state) =>
      state == PermissionState.notAsked || state == PermissionState.denied;

  /// The words for the settings page.
  static String label(PermissionState state) => switch (state) {
    PermissionState.granted => '已允许',
    PermissionState.notAsked => '未询问',
    PermissionState.denied => '已拒绝',
    PermissionState.neverAsk => '已禁止',
  };

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is Permissions &&
          runtimeType == other.runtimeType &&
          location == other.location &&
          notifications == other.notifications &&
          storage == other.storage;

  @override
  int get hashCode =>
      location.hashCode ^ notifications.hashCode ^ storage.hashCode;
}

/// What the core cannot do by itself on Android, and the host provides:
/// the Kotlin layer behind `wifi_assistant/platform`.
///
/// Windows needs none of it from here: the core talks to the system itself,
/// and its tray carries the notifications. [NoopBridge] stands in there.
///
/// What the bridge reports about Wi-Fi are the plain maps the Kotlin layer
/// puts together; `android_format.dart` turns them into the app's models.
abstract class HostBridge {
  /// Whether the Kotlin layer answers.
  bool get isAndroid;

  // -- Permissions and settings --

  Future<Permissions> permissions();

  /// Asks the user for whatever is missing; reports the state after the
  /// answer.
  Future<Permissions> requestPermissions();

  Future<bool> openAppSettings();

  /// Opens the system's location switch page.
  Future<bool> openLocationSettings();

  /// Opens the system's Wi-Fi page.
  Future<bool> openWifiSettings();

  // -- Wi-Fi --

  /// The network the adapter is on; `null` when it is on none.
  Future<Map<Object?, Object?>?> connection();

  /// The networks the system remembers.
  Future<List<Map<Object?, Object?>>> savedNetworks();

  /// The access points around, and whether this call's scan produced them.
  Future<({List<Map<Object?, Object?>> networks, bool fresh})> scan();

  Future<void> join({
    required String ssid,
    required String password,
    required bool hidden,
  });

  /// A reading of the link once a second, as the Kotlin layer takes them.
  Stream<Map<Object?, Object?>> signal();

  /// Fires whenever the network the device is on may have changed.
  Stream<void> networkChanges();

  /// The DNS servers of the active network, as addresses. Android keeps
  /// them out of every file an app may read.
  Future<List<String>> dnsServers();

  // -- Files --

  Future<String?> pickImage();

  /// The files the user picked, copied where the core can read them.
  Future<List<String>> pickFiles();

  /// Where received files are written before the host puts them where the
  /// user finds them.
  Future<Directory?> downloadsDirectory();

  /// Puts a file the share page received where the user finds it, and
  /// answers where that is; `null` when it had to stay in [downloadsDirectory].
  Future<String?> publishDownload(String name);

  // -- The background --

  Future<void> notify({required String title, required String body});

  /// Keeps the app running while it is in the background, until
  /// [stopWatch].
  Future<void> startWatch();

  Future<void> stopWatch();

  /// Leaves the screen without ending the app.
  Future<void> moveToBackground();

  Future<bool> isIgnoringBatteryOptimizations();

  /// Asks the user to let the app keep running when the device dozes.
  Future<bool> requestIgnoreBatteryOptimizations();
}

/// A bridge to nothing: the platform asks for no permission, has no Wi-Fi
/// facts to add, and never keeps the app alive.
class NoopBridge implements HostBridge {
  const NoopBridge();

  @override
  bool get isAndroid => false;

  @override
  Future<Permissions> permissions() async => Permissions.granted;

  @override
  Future<Permissions> requestPermissions() async => Permissions.granted;

  @override
  Future<bool> openAppSettings() async => false;

  @override
  Future<bool> openLocationSettings() async => false;

  @override
  Future<bool> openWifiSettings() async => false;

  @override
  Future<Map<Object?, Object?>?> connection() async => null;

  @override
  Future<List<Map<Object?, Object?>>> savedNetworks() async => const [];

  @override
  Future<({List<Map<Object?, Object?>> networks, bool fresh})> scan() async =>
      (networks: const <Map<Object?, Object?>>[], fresh: true);

  @override
  Future<void> join({
    required String ssid,
    required String password,
    required bool hidden,
  }) async {}

  @override
  Stream<Map<Object?, Object?>> signal() => const Stream.empty();

  @override
  Stream<void> networkChanges() => const Stream.empty();

  @override
  Future<List<String>> dnsServers() async => const [];

  @override
  Future<String?> pickImage() async => null;

  @override
  Future<List<String>> pickFiles() async => const [];

  @override
  Future<Directory?> downloadsDirectory() async => null;

  @override
  Future<String?> publishDownload(String name) async => null;

  @override
  Future<void> notify({required String title, required String body}) async {}

  @override
  Future<void> startWatch() async {}

  @override
  Future<void> stopWatch() async {}

  @override
  Future<void> moveToBackground() async {}

  @override
  Future<bool> isIgnoringBatteryOptimizations() async => true;

  @override
  Future<bool> requestIgnoreBatteryOptimizations() async => false;
}

/// The Kotlin layer, over the platform channels.
class AndroidBridge implements HostBridge {
  const AndroidBridge();

  static const _methods = MethodChannel('wifi_assistant/platform');
  static const _signal = EventChannel('wifi_assistant/signal');
  static const _network = EventChannel('wifi_assistant/network');

  @override
  bool get isAndroid => true;

  @override
  Future<Permissions> permissions() async => _permissions(
    await _methods.invokeMethod<Map<Object?, Object?>>('permissions'),
  );

  @override
  Future<Permissions> requestPermissions() async => _permissions(
    await _methods.invokeMethod<Map<Object?, Object?>>('requestPermissions'),
  );

  static Permissions _permissions(Map<Object?, Object?>? raw) => Permissions(
    location: _state(raw?['location']),
    notifications: _state(raw?['notifications']),
    storage: _state(raw?['storage']),
  );

  static PermissionState _state(Object? name) => switch (name) {
    'granted' => PermissionState.granted,
    'notAsked' => PermissionState.notAsked,
    'denied' => PermissionState.denied,
    _ => PermissionState.neverAsk,
  };

  @override
  Future<bool> openAppSettings() async =>
      await _methods.invokeMethod<bool>('openAppSettings') ?? false;

  @override
  Future<bool> openLocationSettings() async =>
      await _methods.invokeMethod<bool>('openLocationSettings') ?? false;

  @override
  Future<bool> openWifiSettings() async =>
      await _methods.invokeMethod<bool>('openWifiSettings') ?? false;

  @override
  Future<Map<Object?, Object?>?> connection() =>
      _methods.invokeMethod<Map<Object?, Object?>>('connection');

  @override
  Future<List<Map<Object?, Object?>>> savedNetworks() async =>
      await _methods.invokeListMethod<Map<Object?, Object?>>('savedNetworks') ??
      const [];

  @override
  Future<({List<Map<Object?, Object?>> networks, bool fresh})> scan() async {
    final raw = await _methods.invokeMethod<Map<Object?, Object?>>('scan');
    final rows = raw?['networks'] as List<Object?>? ?? const [];
    return (
      networks: [for (final row in rows) row as Map<Object?, Object?>],
      fresh: raw?['fresh'] == true,
    );
  }

  @override
  Future<void> join({
    required String ssid,
    required String password,
    required bool hidden,
  }) => _methods.invokeMethod<void>('join', {
    'ssid': ssid,
    'password': password,
    'hidden': hidden,
  });

  @override
  Stream<Map<Object?, Object?>> signal() =>
      _signal.receiveBroadcastStream().cast<Map<Object?, Object?>>();

  @override
  Stream<void> networkChanges() =>
      _network.receiveBroadcastStream().map<void>((_) {});

  @override
  Future<List<String>> dnsServers() async =>
      await _methods.invokeListMethod<String>('dnsServers') ?? const [];

  @override
  Future<String?> pickImage() => _methods.invokeMethod<String>('pickImage');

  @override
  Future<List<String>> pickFiles() async =>
      await _methods.invokeListMethod<String>('pickFiles') ?? const [];

  @override
  Future<Directory?> downloadsDirectory() async {
    final path = await _methods.invokeMethod<String>('downloadsDirectory');
    return path == null ? null : Directory(path);
  }

  @override
  Future<String?> publishDownload(String name) =>
      _methods.invokeMethod<String>('publishDownload', {'name': name});

  @override
  Future<void> notify({required String title, required String body}) =>
      _methods.invokeMethod<void>('notify', {'title': title, 'body': body});

  @override
  Future<void> startWatch() => _methods.invokeMethod<void>('startWatch');

  @override
  Future<void> stopWatch() => _methods.invokeMethod<void>('stopWatch');

  @override
  Future<void> moveToBackground() =>
      _methods.invokeMethod<void>('moveToBackground');

  @override
  Future<bool> isIgnoringBatteryOptimizations() async =>
      await _methods.invokeMethod<bool>('batteryIgnored') ?? true;

  @override
  Future<bool> requestIgnoreBatteryOptimizations() async =>
      await _methods.invokeMethod<bool>('requestIgnoreBatteryOptimizations') ??
      false;
}

/// The bridge of the platform the app runs on.
HostBridge defaultHostBridge() =>
    Platform.isAndroid ? const AndroidBridge() : const NoopBridge();
