import 'package:flutter/services.dart';

import '../src/rust/api/model.dart';
import '../src/rust/api/wifi.dart';
import 'android_format.dart';
import 'host_bridge.dart';

/// Why a platform layer could not tell what was asked. [code] names the
/// matter, so the interface can offer the way out; [message] says it.
class WifiUnavailable implements Exception {
  const WifiUnavailable(this.code, this.message);

  /// The adapter is switched off.
  static const off = 'off';

  /// Android only tells an app with the location permission.
  static const permission = 'permission';

  /// ...and only while the system's location switch is on.
  static const locationOff = 'locationOff';

  /// The adapter is on no network.
  static const none = 'none';

  final String code;
  final String message;

  /// Whether the user can change it: a permission to grant, a switch to
  /// turn on.
  bool get fixable => code == permission || code == locationOff || code == off;

  @override
  String toString() => 'WifiUnavailable($code): $message';
}

/// What a scan brought back: the networks and the core's channel plans, and
/// a note when they are not what the user expects.
typedef WifiScan = ({ScanResult result, String? note});

/// The networks the system remembers, and a note on what it left out.
typedef SavedNetworks = ({List<SavedProfile> profiles, String? note});

/// Where the Wi-Fi page gets its facts.
///
/// Windows has the core read them from the system. Android lets an app see
/// its Wi-Fi only through the platform layer, so there the Kotlin layer
/// reports and the core only does the arithmetic.
abstract class WifiSource {
  /// The network the adapter is on; throws, saying why, when there is none
  /// to tell.
  Future<WifiConnection> connection();

  /// A reading of the link once a second.
  Stream<SignalSample> signal();

  /// Ends the readings.
  Future<void> stopSignal();

  /// Looks for the access points around; takes a few seconds.
  Future<WifiScan> scan();

  Future<SavedNetworks> savedProfiles();

  /// Joins a network, saving its key the way the system does when the
  /// password is typed in. Throws, saying why, when it did not work out.
  Future<void> join({
    required String ssid,
    required String password,
    required bool hidden,
  });
}

/// The core's own Wi-Fi side.
class RustWifiSource implements WifiSource {
  const RustWifiSource();

  @override
  Future<WifiConnection> connection() => wifiConnection();

  @override
  Stream<SignalSample> signal() => wifiSignalStream();

  @override
  Future<void> stopSignal() => wifiSignalStop();

  @override
  Future<WifiScan> scan() async => (result: await wifiScan(), note: null);

  @override
  Future<SavedNetworks> savedProfiles() async =>
      (profiles: await wifiSavedProfiles(), note: null);

  @override
  Future<void> join({
    required String ssid,
    required String password,
    required bool hidden,
  }) => wifiJoin(ssid: ssid, password: password, hidden: hidden);
}

/// What Android says, through the Kotlin layer.
class AndroidWifiSource implements WifiSource {
  const AndroidWifiSource(this.bridge);

  final HostBridge bridge;

  /// The Kotlin layer answers a refusal with its code; it becomes a
  /// [WifiUnavailable] the interface can act on.
  static Future<T> _told<T>(Future<T> call) async {
    try {
      return await call;
    } on PlatformException catch (e) {
      throw WifiUnavailable(e.code, e.message ?? '系统没有回应');
    }
  }

  @override
  Future<WifiConnection> connection() async {
    final raw = await _told(bridge.connection());
    if (raw == null) {
      throw const WifiUnavailable(WifiUnavailable.none, 'Wi-Fi 未连接到网络');
    }
    return connectionFrom(raw);
  }

  @override
  Stream<SignalSample> signal() => bridge.signal().asyncMap(sampleFrom);

  @override
  Future<void> stopSignal() async {
    // The readings end on their own once nobody listens.
  }

  @override
  Future<WifiScan> scan() async {
    final watch = Stopwatch()..start();
    final raw = await _told(bridge.scan());
    // Which of them the system remembers; not the point of the scan, so a
    // refusal here is no loss.
    final saved = await savedProfiles()
        .then((loaded) => loaded.profiles.map((p) => p.ssid).toSet())
        .catchError((Object _) => const <String>{});
    final networks =
        <WlanNetwork>[
          for (final row in raw.networks) await networkFrom(row, saved: saved),
        ]..sort((a, b) {
          final bySignal = b.signal.compareTo(a.signal);
          return bySignal != 0 ? bySignal : a.ssid.compareTo(b.ssid);
        });
    final result = ScanResult(
      networks: networks,
      plans: await wifiChannelPlans(networks: networks),
      durationMs: BigInt.from(watch.elapsedMilliseconds),
    );
    return (
      result: result,
      note: raw.fresh ? null : '系统限制了扫描次数（两分钟内最多 4 次），这次显示的是最近一次扫描的结果。',
    );
  }

  @override
  Future<SavedNetworks> savedProfiles() async {
    final profiles = [
      for (final row in await _told(bridge.savedNetworks())) profileFrom(row),
    ];
    // From Android 10 on, the system shows an app its own suggestions at
    // most, and not the networks the user saved.
    return (
      profiles: profiles,
      note: profiles.isEmpty
          ? '此系统不向应用开放已保存的网络列表，这里列不出来。'
          : '系统不向应用提供已保存网络的密码，所以这里看不到密码，也做不出二维码。'
                '要生成二维码，请到「二维码」页输入密码。',
    );
  }

  @override
  Future<void> join({
    required String ssid,
    required String password,
    required bool hidden,
  }) => _told(bridge.join(ssid: ssid, password: password, hidden: hidden));
}

/// The source of the platform the app runs on: Android's system where the
/// Kotlin layer answers, the core anywhere else.
WifiSource defaultWifiSource(HostBridge bridge) =>
    bridge.isAndroid ? AndroidWifiSource(bridge) : const RustWifiSource();
