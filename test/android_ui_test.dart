import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wifi_assistant/core/devices_controller.dart';
import 'package:wifi_assistant/core/host_controller.dart';
import 'package:wifi_assistant/core/runtime.dart';
import 'package:wifi_assistant/core/transfer_controller.dart';
import 'package:wifi_assistant/core/watch_controller.dart';
import 'package:wifi_assistant/platform/host_bridge.dart';
import 'package:wifi_assistant/platform/wifi_source.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/pages/home_shell.dart';
import 'package:wifi_assistant/ui/pages/settings_page.dart';
import 'package:wifi_assistant/ui/pages/transfer_page.dart';

import 'support/fake_api.dart';
import 'support/fake_bridge.dart';

/// The whole app on Android, on a stand-in for its Kotlin layer: what the
/// pages say when the platform will not tell, and what they ask it for.
void main() {
  setUp(RustLib.dispose);

  const phoneId = 'AA:00:00:00:00:09';

  /// A link the pages can show.
  const link = {'ssid': 'xiaonan', 'rssi': -50, 'frequencyMhz': 5180};

  Widget app(Widget home) =>
      MaterialApp(theme: ThemeData(useMaterial3: true), home: home);

  /// A phone-sized window: the navigation is a bar at the bottom.
  void phoneWindow(WidgetTester tester) {
    tester.view.physicalSize = const Size(420, 2600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  FakeBridge bridgeOf() {
    final bridge = FakeBridge();
    addTearDown(bridge.close);
    return bridge;
  }

  Future<AppRuntime> runtimeOf(FakeApi fake, FakeBridge bridge) async {
    RustLib.initMock(api: fake);
    final runtime = AppRuntime(
      dataDirProvider: () async => Directory.systemTemp,
      bridge: bridge,
    );
    await runtime.start();
    addTearDown(runtime.dispose);
    return runtime;
  }

  /// The whole app on a fake core and the Kotlin stand-in, on a phone.
  /// `settle` is off for a test whose watch keeps a spinner turning.
  Future<(FakeApi, FakeBridge)> booted(
    WidgetTester tester, {
    void Function(FakeApi)? tune,
    void Function(FakeBridge)? host,
    bool settle = true,
  }) async {
    final fake = FakeApi()..nextScan = [finished(0)];
    tune?.call(fake);
    final bridge = bridgeOf();
    host?.call(bridge);
    final runtime = await runtimeOf(fake, bridge);
    phoneWindow(tester);
    await tester.pumpWidget(app(HomeShell(runtime: runtime)));
    if (settle) {
      await tester.pumpAndSettle();
    } else {
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
    }
    return (fake, bridge);
  }

  Future<void> openTab(WidgetTester tester, String label) async {
    await tester.tap(find.widgetWithText(NavigationDestination, label));
    await tester.pumpAndSettle();
  }

  /// Lets the tree go without a message's timer or a watch's spinner
  /// lingering.
  Future<void> tearDownTree(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
  }

  group('Wi-Fi page', () {
    testWidgets(
      'without the location permission it says so and offers to grant it',
      (tester) async {
        final (_, bridge) = await booted(
          tester,
          host: (bridge) => bridge.failures['connection'] = PlatformException(
            code: WifiUnavailable.permission,
            message: '需要定位权限：安卓只向有定位权限的应用提供 WiFi 信息',
          ),
        );
        await openTab(tester, '网络');

        expect(find.text('需要定位权限：安卓只向有定位权限的应用提供 WiFi 信息'), findsOneWidget);
        expect(find.text('重新检测'), findsOneWidget);
        expect(
          bridge.calls,
          isNot(contains('requestPermissions')),
          reason: 'asked for only when the user taps',
        );

        // The user grants it: the page reads the connection again.
        bridge.link = link;
        await tester.tap(find.text('授予定位权限'));
        await tester.pumpAndSettle();

        expect(bridge.calls, contains('requestPermissions'));
        expect(find.text('xiaonan'), findsOneWidget);
        expect(find.text('授予定位权限'), findsNothing);
        await tearDownTree(tester);
      },
    );

    testWidgets('a location switch that is off sends the user to it', (
      tester,
    ) async {
      final (_, bridge) = await booted(
        tester,
        host: (bridge) => bridge.failures['connection'] = PlatformException(
          code: WifiUnavailable.locationOff,
          message: '定位服务没有打开',
        ),
      );
      await openTab(tester, '网络');

      await tester.tap(find.text('打开定位设置'));
      await tester.pumpAndSettle();
      expect(
        bridge.calls,
        containsAllInOrder(['openLocationSettings', 'connection']),
      );
      await tearDownTree(tester);
    });

    testWidgets('a scan the system did not run shows what it has and says so', (
      tester,
    ) async {
      await booted(
        tester,
        host: (bridge) => bridge
          ..link = link
          ..around = (
            networks: [
              {
                'ssid': 'neighbour',
                'bssid': '02:00:00:00:00:01',
                'rssi': -62,
                'frequencyMhz': 2437,
                'auth': 'WPA2-Personal',
                'cipher': 'AES',
              },
            ],
            fresh: false,
          ),
      );
      await openTab(tester, '网络');
      await tester.tap(find.widgetWithText(Tab, '信道分析'));
      await tester.pumpAndSettle();
      expect(find.text('neighbour'), findsNothing);

      await tester.tap(find.text('扫描'));
      await tester.pumpAndSettle();

      expect(find.text('neighbour'), findsOneWidget);
      expect(find.textContaining('系统限制了扫描次数'), findsOneWidget);
      await tearDownTree(tester);
    });

    testWidgets('a refused scan offers the way out under its message', (
      tester,
    ) async {
      final (_, bridge) = await booted(
        tester,
        host: (bridge) => bridge
          ..link = link
          ..failures['scan'] = PlatformException(
            code: WifiUnavailable.permission,
            message: '需要定位权限',
          ),
      );
      await openTab(tester, '网络');
      await tester.tap(find.widgetWithText(Tab, '信道分析'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('扫描'));
      await tester.pumpAndSettle();

      expect(find.text('需要定位权限'), findsOneWidget);
      expect(find.widgetWithText(TextButton, '授予定位权限'), findsOneWidget);

      // Granted: the scan runs.
      await tester.tap(find.text('授予定位权限'));
      await tester.pumpAndSettle();
      expect(bridge.calls, containsAllInOrder(['requestPermissions', 'scan']));
      expect(find.text('需要定位权限'), findsNothing);
      await tearDownTree(tester);
    });

    testWidgets('saved networks say what the system left out', (tester) async {
      await booted(
        tester,
        host: (bridge) => bridge.remembered = [
          {'ssid': 'xiaonan', 'auth': 'WPA2-Personal', 'open': false},
        ],
      );
      await openTab(tester, '网络');
      await tester.tap(find.widgetWithText(Tab, '已保存网络'));
      await tester.pumpAndSettle();

      expect(find.textContaining('系统不向应用提供已保存网络的密码'), findsOneWidget);
      expect(find.textContaining('密码只在本机显示'), findsNothing);

      await tester.tap(find.text('xiaonan'));
      await tester.pumpAndSettle();
      expect(find.text('系统不向应用提供已保存网络的密码'), findsOneWidget);
      expect(find.text('企业级（802.1X）网络没有可分享的密码'), findsNothing);
      expect(find.text('显示密码'), findsNothing);
      await tearDownTree(tester);
    });

    testWidgets('with nothing remembered the list is said to be closed', (
      tester,
    ) async {
      await booted(tester);
      await openTab(tester, '网络');
      await tester.tap(find.widgetWithText(Tab, '已保存网络'));
      await tester.pumpAndSettle();

      expect(find.textContaining('不向应用开放已保存的网络列表'), findsOneWidget);
      expect(find.text('没有已保存的网络'), findsNothing);
      await tearDownTree(tester);
    });

    testWidgets('a code is read off a picture the system picked, and joined', (
      tester,
    ) async {
      final (fake, bridge) = await booted(
        tester,
        tune: (fake) => fake.qrReadings = [wifiCode('xiaonan', 'secret')],
        host: (bridge) => bridge.picture = '/cache/picked/1-code.jpg',
      );
      await openTab(tester, '网络');
      await tester.tap(find.widgetWithText(Tab, '二维码'));
      await tester.pumpAndSettle();

      // Android keeps no picture on the clipboard an app may read.
      expect(find.text('读取剪贴板'), findsNothing);
      expect(find.text('选择图片'), findsOneWidget);

      await tester.tap(find.text('选择图片'));
      await tester.pumpAndSettle();
      expect(fake.toolArgs['qr-read'], {'path': '/cache/picked/1-code.jpg'});
      expect(bridge.calls, contains('pickImage'));

      await tester.tap(find.text('连接此网络'));
      await tester.pumpAndSettle();
      expect(bridge.joined, (
        ssid: 'xiaonan',
        password: 'secret',
        hidden: false,
      ));
      expect(fake.calls, isNot(contains('wifi-join')));
      await tearDownTree(tester);
    });
  });

  group('host', () {
    PopScope scope(WidgetTester tester) => tester.widget<PopScope>(
      // Its type argument is whatever the shell's closure inferred.
      find.byWidgetPredicate((w) => w is PopScope),
    );

    testWidgets('the back button only leaves the screen while something runs', (
      tester,
    ) async {
      final (_, bridge) = await booted(tester);
      expect(
        scope(tester).canPop,
        isTrue,
        reason: 'nothing runs in the background',
      );

      await openTab(tester, '设置');
      await tester.tap(find.text('后台巡检'));
      // No `pumpAndSettle`: a running watch keeps a progress indicator turning.
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));

      expect(bridge.keeping, [
        'startWatch',
      ], reason: 'the watch needs the app alive');
      expect(scope(tester).canPop, isFalse);
      scope(tester).onPopInvokedWithResult!(false, null);
      await tester.pump();
      expect(bridge.calls, contains('moveToBackground'));

      await tester.tap(find.text('后台巡检'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(bridge.keeping, ['startWatch', 'stopWatch']);
      expect(scope(tester).canPop, isTrue);
      await tearDownTree(tester);
    });

    testWidgets('a change the user does not see goes out as a notification', (
      tester,
    ) async {
      final phone = lanDevice(
        '192.168.1.9',
        mac: phoneId,
        vendor: 'Apple',
        hostname: 'iphone',
        type: DeviceType.phone,
      );
      final (fake, bridge) = await booted(
        tester,
        settle: false,
        tune: (fake) => fake
          ..watchSettingsValue = WatchSettings(
            enabled: true,
            intervalSecs: BigInt.from(60),
            notifyNew: true,
            notifyState: true,
          )
          // The watch's stream stays open until the test sends its sweep.
          ..toolScripts['watch-start'] = null,
        host: (bridge) => bridge.link = link,
      );
      // The user has left the app.
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      addTearDown(
        () => tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        ),
      );

      fake.emitTool(
        'watch-start',
        watchEventOf(
          1,
          online: 1,
          change: presenceLine(phoneId, PresenceKind.online, DateTime.now()),
          notify: true,
          devices: [phone],
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));

      expect(find.textContaining('设备上线：'), findsNothing);
      expect(bridge.notes.single.title, '设备上线');
      expect(fake.calls, isNot(contains('tray-notify')));
      await tearDownTree(tester);
    });

    testWidgets('coming back from the settings reads the connection again', (
      tester,
    ) async {
      final (_, bridge) = await booted(
        tester,
        host: (bridge) => bridge.failures['connection'] = PlatformException(
          code: WifiUnavailable.locationOff,
          message: '定位服务没有打开',
        ),
      );
      await openTab(tester, '网络');
      expect(find.text('定位服务没有打开'), findsOneWidget);
      bridge.link = link;

      // The user comes back from the system's settings.
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pumpAndSettle();

      expect(find.text('xiaonan'), findsOneWidget);
      await tearDownTree(tester);
    });

    testWidgets('another network has everything read again', (tester) async {
      final (fake, bridge) = await booted(tester);
      expect(fake.calls.where((c) => c == 'scan').length, 1);
      expect(fake.calls.where((c) => c == 'core-set-dns').length, isZero);

      bridge.changes.add(null);
      await tester.pumpAndSettle();

      expect(
        fake.calls.where((c) => c == 'scan').length,
        2,
        reason: 'the devices of the new network',
      );
      expect(bridge.calls.where((c) => c == 'connection').length, 2);
      await tearDownTree(tester);
    });
  });

  group('settings page', () {
    testWidgets('what Android asks for is listed, with the way to each', (
      tester,
    ) async {
      final fake = FakeApi();
      final bridge = bridgeOf()
        ..granted = const Permissions(
          location: PermissionState.neverAsk,
          notifications: PermissionState.notAsked,
          storage: PermissionState.granted,
        )
        ..afterAsking = const Permissions(
          location: PermissionState.neverAsk,
          notifications: PermissionState.granted,
          storage: PermissionState.granted,
        )
        ..batteryUnrestricted = false;
      final runtime = await runtimeOf(fake, bridge);
      final watch = WatchController();
      addTearDown(watch.dispose);
      final host = HostController(bridge: bridge);
      addTearDown(host.dispose);
      await watch.load();
      await tester.pumpWidget(
        app(SettingsPage(runtime: runtime, watch: watch, host: host)),
      );
      await tester.pumpAndSettle();

      expect(find.text('安卓权限与后台'), findsOneWidget);
      expect(find.text('关闭窗口时收进托盘'), findsNothing);

      // Refused for good: only the app's page in the settings can change it.
      expect(find.text('打开设置'), findsOneWidget);
      await tester.tap(find.text('打开设置'));
      await tester.pumpAndSettle();
      expect(bridge.calls, contains('openAppSettings'));

      await tester.tap(find.text('允许'));
      await tester.pumpAndSettle();
      expect(bridge.calls, contains('requestPermissions'));
      expect(
        find.text('允许'),
        findsNothing,
        reason: 'the notifications are granted',
      );

      await tester.tap(find.text('取消优化'));
      await tester.pumpAndSettle();
      expect(bridge.calls, contains('requestIgnoreBatteryOptimizations'));
      expect(find.text('取消优化'), findsNothing);
      await tearDownTree(tester);
    });

    testWidgets('on Windows the Android section is not there', (tester) async {
      final fake = FakeApi();
      RustLib.initMock(api: fake);
      final runtime = AppRuntime(
        dataDirProvider: () async => Directory.systemTemp,
      );
      await runtime.start();
      addTearDown(runtime.dispose);
      final watch = WatchController();
      addTearDown(watch.dispose);
      final host = HostController();
      addTearDown(host.dispose);
      await watch.load();
      await tester.pumpWidget(
        app(SettingsPage(runtime: runtime, watch: watch, host: host)),
      );
      await tester.pumpAndSettle();

      expect(find.text('安卓权限与后台'), findsNothing);
      await tearDownTree(tester);
    });
  });

  group('share page', () {
    testWidgets('a file that arrived is recorded with where it was put', (
      tester,
    ) async {
      final fake = FakeApi();
      final bridge = bridgeOf();
      final share = TransferController.forPlatform(bridge);
      final devices = DevicesController();
      addTearDown(share.dispose);
      addTearDown(devices.dispose);
      await runtimeOf(fake, bridge);
      await share.load();
      await devices.load();
      phoneWindow(tester);
      await tester.pumpWidget(
        app(TransferPage(transfer: share, devices: devices)),
      );
      await tester.pumpAndSettle();

      expect(find.text('系统的「下载」文件夹'), findsOneWidget);
      expect(
        find.text('更改'),
        findsNothing,
        reason: 'Android has no folder dialog',
      );
      // The records are shown while sharing, or once there is one.
      expect(find.text('接收的文件保存在'), findsNothing);

      fake.emitTool(
        'transfer-events',
        TransferEvent(
          direction: TransferDirection.receive,
          kind: TransferKind.done,
          name: 'cat.jpg',
          bytes: BigInt.from(2048),
          total: BigInt.from(2048),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('已接收 cat.jpg'), findsOneWidget);
      expect(find.text('已存到 下载/cat.jpg'), findsOneWidget);
      expect(find.text('打开接收文件夹'), findsNothing);
      await tearDownTree(tester);
    });
  });
}
