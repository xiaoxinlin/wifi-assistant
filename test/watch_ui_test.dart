import 'dart:io';

import 'package:flutter/services.dart'; // ignore: unnecessary_import
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wifi_assistant/core/devices_controller.dart';
import 'package:wifi_assistant/core/host_controller.dart';
import 'package:wifi_assistant/core/runtime.dart';
import 'package:wifi_assistant/core/watch_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/pages/device_detail_page.dart';
import 'package:wifi_assistant/ui/pages/home_shell.dart';
import 'package:wifi_assistant/ui/pages/devices_page.dart';
import 'package:wifi_assistant/ui/pages/settings_page.dart';

import 'support/fake_api.dart';

/// The parts of the UI the watch shows up in: the strip on the devices
/// page, the history on the detail page, and the settings.
void main() {
  setUp(RustLib.dispose);

  const phoneId = 'AA:00:00:00:00:09';

  Future<AppRuntime> bootRuntime() async {
    final runtime = AppRuntime(
      dataDirProvider: () async => Directory.systemTemp,
    );
    await runtime.start();
    addTearDown(runtime.dispose);
    return runtime;
  }

  /// A controller whose last sweep found a phone, with the store remembering
  /// it too.
  Future<DevicesController> withPhone(FakeApi fake) async {
    final phone = lanDevice(
      '192.168.1.9',
      mac: phoneId,
      vendor: 'Apple',
      hostname: 'iphone',
      type: DeviceType.phone,
    );
    fake
      ..known = [knownDevice(phone.id, ip: phone.ipv4, type: DeviceType.phone)]
      ..nextScan = [started(254), found(phone), finished(1)];
    RustLib.initMock(api: fake);
    final controller = DevicesController();
    addTearDown(controller.dispose);
    await controller.load();
    await controller.scan();
    return controller;
  }

  WatchController watchOf(FakeApi fake) {
    final watch = WatchController();
    addTearDown(watch.dispose);
    return watch;
  }

  /// A tall window, so a whole detail page fits without scrolling.
  void tallWindow(WidgetTester tester, [double height = 3400]) {
    tester.view.physicalSize = Size(1000, height);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
  }

  /// The strip's button, by what it says on hover.
  IconButton stripButton(WidgetTester tester, String tooltip) =>
      tester.widget<IconButton>(
        find.byWidgetPredicate((w) => w is IconButton && w.tooltip == tooltip),
      );

  Widget app(Widget home) =>
      MaterialApp(theme: ThemeData(useMaterial3: true), home: home);

  group('devices page', () {
    testWidgets('the watch strip turns the watch on and off', (tester) async {
      final fake = FakeApi();
      final controller = await withPhone(fake);
      final runtime = await bootRuntime();
      final watch = watchOf(fake);
      await tester.pumpWidget(
        app(DevicesPage(runtime: runtime, devices: controller, watch: watch)),
      );
      await tester.pumpAndSettle();

      // The settings were not read yet: the button waits.
      expect(find.text('防蹭网巡检未开启'), findsOneWidget);
      expect(stripButton(tester, '开启巡检').onPressed, isNull);

      await watch.load();
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('开启巡检'));
      await tester.pumpAndSettle();

      expect(watch.settings.enabled, isTrue);
      expect(fake.watchSettingsValue.enabled, isTrue);
      expect(find.text('防蹭网巡检已开启'), findsOneWidget);
      expect(find.textContaining('等待第一轮'), findsOneWidget);

      await tester.tap(find.byTooltip('暂停巡检'));
      await tester.pumpAndSettle();

      expect(watch.settings.enabled, isFalse);
      expect(fake.watchSettingsValue.enabled, isFalse);
      expect(find.text('防蹭网巡检未开启'), findsOneWidget);
    });

    testWidgets('the strip follows the sweeps of a running watch', (
      tester,
    ) async {
      final fake = FakeApi()..nextScan = [finished(0)];
      RustLib.initMock(api: fake);
      final controller = DevicesController();
      addTearDown(controller.dispose);
      await controller.load();
      final runtime = await bootRuntime();
      final watch = watchOf(fake);
      fake.toolScripts['watch-start'] = [watchEventOf(4, online: 6)];
      await tester.pumpWidget(
        app(DevicesPage(runtime: runtime, devices: controller, watch: watch)),
      );
      await tester.pumpAndSettle();

      await watch.update((s) => s.copyWith(enabled: true, intervalSecs: 30));
      await tester.pumpAndSettle();

      expect(find.textContaining('每 30 秒 一轮 · 第 4 轮 · 在线 6 台'), findsOneWidget);
    });
  });

  group('detail page', () {
    testWidgets('saves a picked icon and the mute flag', (tester) async {
      tallWindow(tester);
      final fake = FakeApi();
      final controller = await withPhone(fake);
      final runtime = await bootRuntime();
      await tester.pumpWidget(
        app(
          DevicesPage(
            runtime: runtime,
            devices: controller,
            watch: watchOf(fake),
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.text('iphone'));
      await tester.pumpAndSettle();
      // Nothing picked: "自动" is the choice in force.
      expect(
        tester
            .widget<ChoiceChip>(find.widgetWithText(ChoiceChip, '自动'))
            .selected,
        isTrue,
      );

      await tester.tap(find.widgetWithText(ChoiceChip, '手机'));
      await tester.pump();
      await tester.tap(find.text('不提醒这台设备'));
      await tester.pump();

      await tester.tap(find.text('保存'));
      await tester.pumpAndSettle();

      final record = fake.known.firstWhere((d) => d.id == phoneId);
      expect(record.meta.icon, 'phone');
      expect(record.meta.muted, isTrue);
      expect(
        record.meta.known,
        isFalse,
        reason: 'the other flags stay as they were',
      );
      expect(find.text('已保存'), findsOneWidget);
    });

    testWidgets('lists the comings and goings by day', (tester) async {
      tallWindow(tester);
      final now = DateTime.now();
      final fake = FakeApi();
      final controller = await withPhone(fake);
      await bootRuntime();
      final watch = watchOf(fake);
      fake.history = [
        presenceLine(
          phoneId,
          PresenceKind.offline,
          now.subtract(const Duration(minutes: 5)),
        ),
        presenceLine(
          phoneId,
          PresenceKind.online,
          now.subtract(const Duration(hours: 3)),
          firstTime: true,
        ),
        presenceLine(
          phoneId,
          PresenceKind.online,
          now.subtract(const Duration(days: 1, hours: 2)),
        ),
      ];
      await tester.pumpWidget(
        app(DeviceDetailPage(devices: controller, id: phoneId, watch: watch)),
      );
      await tester.pumpAndSettle();

      expect(find.text('出现记录'), findsOneWidget);
      expect(find.text('今天'), findsOneWidget);
      expect(find.text('昨天'), findsOneWidget);
      expect(find.text('上线 · 首次发现'), findsOneWidget);
      expect(find.text('离线'), findsOneWidget);
      expect(find.text('上线'), findsOneWidget);
      expect(fake.calls.where((c) => c == 'presence-history'), hasLength(1));
    });

    testWidgets('a long history is shown a page at a time', (tester) async {
      tallWindow(tester);
      final now = DateTime.now();
      final fake = FakeApi();
      final controller = await withPhone(fake);
      await bootRuntime();
      fake.history = [
        for (var i = 0; i < 23; i++)
          presenceLine(
            phoneId,
            i.isEven ? PresenceKind.online : PresenceKind.offline,
            now.subtract(Duration(minutes: i + 1)),
          ),
      ];
      await tester.pumpWidget(
        app(
          DeviceDetailPage(
            devices: controller,
            id: phoneId,
            watch: watchOf(fake),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('显示更多（还有 3 条）'), findsOneWidget);
      expect(find.text('上线'), findsNWidgets(10));

      await tester.tap(find.text('显示更多（还有 3 条）'));
      await tester.pumpAndSettle();

      expect(find.textContaining('显示更多'), findsNothing);
      expect(find.text('上线'), findsNWidgets(12));
    });

    testWidgets('a sweep of the watch refreshes the history', (tester) async {
      tallWindow(tester);
      final now = DateTime.now();
      final fake = FakeApi();
      final controller = await withPhone(fake);
      await bootRuntime();
      final watch = watchOf(fake);
      fake.history = [
        presenceLine(
          phoneId,
          PresenceKind.online,
          now.subtract(const Duration(minutes: 5)),
        ),
      ];
      await tester.pumpWidget(
        app(DeviceDetailPage(devices: controller, id: phoneId, watch: watch)),
      );
      await tester.pumpAndSettle();
      expect(find.text('上线'), findsOneWidget);

      // The next sweep has a line that was not there before.
      fake.history = [
        presenceLine(phoneId, PresenceKind.offline, now),
        presenceLine(
          phoneId,
          PresenceKind.online,
          now.subtract(const Duration(minutes: 5)),
        ),
      ];
      fake.toolScripts['watch-start'] = [watchEventOf(1)];
      await watch.update((s) => s.copyWith(enabled: true));
      await tester.pumpAndSettle();

      expect(find.text('离线'), findsOneWidget);
      expect(fake.calls.where((c) => c == 'presence-history'), hasLength(2));
    });

    testWidgets('a device without history says so', (tester) async {
      tallWindow(tester);
      final fake = FakeApi();
      final controller = await withPhone(fake);
      await bootRuntime();

      await tester.pumpWidget(
        app(
          DeviceDetailPage(
            devices: controller,
            id: phoneId,
            watch: watchOf(fake),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.textContaining('还没有记录'), findsOneWidget);
    });
  });

  group('shell', () {
    /// The whole app on a fake core whose watch, left on, reports one sweep
    /// that found [devices] and, with [change], one change worth telling.
    Future<FakeApi> booted(
      WidgetTester tester,
      List<LanDevice> devices, {
      PresenceEvent? change,
      List<KnownDevice> known = const [],
      bool trayCap = false,
    }) async {
      final fake = FakeApi()
        ..nextScan = [finished(0)]
        ..known = List.of(known)
        ..trayCap = trayCap
        ..watchSettingsValue = WatchSettings(
          enabled: true,
          intervalSecs: BigInt.from(60),
          notifyNew: true,
          notifyState: true,
        );
      fake.toolScripts['watch-start'] = [
        watchEventOf(
          1,
          online: devices.length,
          change: change,
          notify: change != null,
          devices: devices,
        ),
      ];
      RustLib.initMock(api: fake);
      final runtime = await bootRuntime();
      await tester.pumpWidget(app(HomeShell(runtime: runtime)));
      await tester.pumpAndSettle();
      return fake;
    }

    LanDevice phone() => lanDevice(
      '192.168.1.9',
      mac: phoneId,
      vendor: 'Apple',
      hostname: 'iphone',
      type: DeviceType.phone,
    );

    /// Stops and restarts the watch from the strip, so the next sweep
    /// reports [event] while no manual scan is on.
    Future<void> nextSweep(
      WidgetTester tester,
      FakeApi fake,
      WatchEvent event,
    ) async {
      await tester.tap(find.byTooltip('暂停巡检'));
      await tester.pumpAndSettle();
      fake.toolScripts['watch-start'] = [event];
      await tester.tap(find.byTooltip('开启巡检'));
      await tester.pumpAndSettle();
    }

    testWidgets('the device list follows the watch', (tester) async {
      final fake = await booted(
        tester,
        [],
        known: [knownDevice(phoneId, ip: '192.168.1.9')],
      );
      expect(find.text('离线 · 1'), findsOneWidget);

      await nextSweep(
        tester,
        fake,
        watchEventOf(1, online: 1, devices: [phone()]),
      );

      expect(find.text('在线 · 1'), findsOneWidget);
      expect(find.text('离线 · 1'), findsNothing);
      expect(find.text('iphone'), findsOneWidget);
      expect(find.text('Apple · 192.168.1.9'), findsOneWidget);
      expect(fake.calls, contains('scan'));
    });

    testWidgets('the detail page opened from the list shows the history', (
      tester,
    ) async {
      tallWindow(tester);
      final fake = await booted(
        tester,
        [],
        known: [knownDevice(phoneId, ip: '192.168.1.9')],
      );
      await nextSweep(tester, fake, watchEventOf(1, devices: [phone()]));
      fake.history = [
        presenceLine(
          phoneId,
          PresenceKind.online,
          DateTime.now(),
          firstTime: true,
        ),
      ];

      await tester.tap(find.text('iphone'));
      await tester.pumpAndSettle();

      expect(find.text('设备详情'), findsOneWidget);
      expect(find.text('出现记录'), findsOneWidget);
      expect(find.text('上线 · 首次发现'), findsOneWidget);
      expect(fake.calls, contains('presence-history'));
    });

    testWidgets('a change worth telling is said in the window in front', (
      tester,
    ) async {
      await booted(tester, [
        phone(),
      ], change: presenceLine(phoneId, PresenceKind.online, DateTime.now()));

      expect(find.text('设备上线：iphone（192.168.1.9）上线了'), findsOneWidget);
      expect(find.text('扫描'), findsOneWidget);

      // Let the message leave before the tree goes, or its timer lingers.
      await tester.pumpWidget(const SizedBox());
      await tester.pump();
    });

    testWidgets('the message in the window goes away by itself', (
      tester,
    ) async {
      // A bar with an action stays until tapped unless told otherwise, and
      // one that never leaves covers the bottom of every page.
      await booted(tester, [
        phone(),
      ], change: presenceLine(phoneId, PresenceKind.online, DateTime.now()));
      expect(find.textContaining('设备上线：'), findsOneWidget);

      await tester.pump(const Duration(seconds: 7));
      await tester.pumpAndSettle();

      expect(find.textContaining('设备上线：'), findsNothing);
      expect(find.text('扫描'), findsNothing);
    });

    testWidgets('an alias the user gave names the device in the message', (
      tester,
    ) async {
      await booted(
        tester,
        [phone()],
        known: [knownDevice(phoneId, ip: '192.168.1.9', alias: '爸爸的手机')],
        change: presenceLine(phoneId, PresenceKind.offline, DateTime.now()),
      );

      expect(find.text('设备离线：爸爸的手机（192.168.1.9）离线了'), findsOneWidget);

      await tester.pumpWidget(const SizedBox());
      await tester.pump();
    });

    testWidgets('a window parked in the tray is told by the balloon', (
      tester,
    ) async {
      // The runner's side of the window channel; the tray is offered.
      const channel = MethodChannel('wifi_assistant/window');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async => null);
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      final fake = await booted(
        tester,
        [phone()],
        known: [knownDevice(phoneId, ip: '192.168.1.9')],
        change: presenceLine(phoneId, PresenceKind.online, DateTime.now()),
        trayCap: true,
      );
      expect(find.textContaining('设备上线：'), findsOneWidget);

      // The user closes the window: it is parked, and told so once.
      ServicesBinding.instance.channelBuffers.push(
        'wifi_assistant/window',
        const StandardMethodCodec().encodeMethodCall(
          const MethodCall('hidden'),
        ),
        (ByteData? _) {},
      );
      await tester.pumpAndSettle();
      expect(fake.toolArgs['tray-notify']?['title'], 'WiFi 助手仍在后台运行');

      // The next change goes to the tray instead of the window nobody sees.
      await nextSweep(
        tester,
        fake,
        watchEventOf(
          1,
          online: 1,
          change: presenceLine(phoneId, PresenceKind.offline, DateTime.now()),
          notify: true,
          devices: [phone()],
        ),
      );

      expect(find.textContaining('设备离线：'), findsNothing);
      expect(fake.toolArgs['tray-notify']?['title'], '设备离线');
      expect(fake.toolArgs['tray-notify']?['body'], 'iphone（192.168.1.9）离线了');

      await tester.pumpWidget(const SizedBox());
      await tester.pump();
    });
  });

  group('settings page', () {
    testWidgets('turning the watch on stores the setting and starts it', (
      tester,
    ) async {
      final fake = FakeApi();
      RustLib.initMock(api: fake);
      final runtime = await bootRuntime();
      final watch = watchOf(fake);
      final host = HostController();
      addTearDown(host.dispose);
      await watch.load();
      await tester.pumpWidget(
        app(SettingsPage(runtime: runtime, watch: watch, host: host)),
      );
      await tester.pumpAndSettle();

      expect(find.text('后台巡检'), findsOneWidget);
      expect(find.text('巡检间隔'), findsNothing);

      await tester.tap(find.text('后台巡检'));
      // No `pumpAndSettle`: a running watch keeps a progress indicator
      // turning.
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));

      expect(watch.settings.enabled, isTrue);
      expect(fake.watchSettingsValue.enabled, isTrue);
      expect(fake.calls, [
        'watch-settings',
        'watch-set-settings',
        'watch-start',
      ]);
      expect(find.text('巡检间隔'), findsOneWidget);
      expect(find.textContaining('等待第一轮'), findsOneWidget);

      // The interval is picked from the usual choices.
      await tester.tap(find.text('1 分钟'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(find.text('5 分钟').last);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));

      expect(fake.watchSettingsValue.intervalSecs, BigInt.from(300));
      expect(fake.calls.where((c) => c == 'watch-start'), hasLength(1));

      // Turning the notifications off is stored too.
      await tester.tap(find.text('发现新设备时提醒'));
      await tester.pump();
      expect(fake.watchSettingsValue.notifyNew, isFalse);
    });

    testWidgets('the tray section is only offered with a tray', (tester) async {
      final fake = FakeApi();
      RustLib.initMock(api: fake);
      final runtime = await bootRuntime();
      final watch = watchOf(fake);
      final host = HostController();
      addTearDown(host.dispose);
      await watch.load();
      await tester.pumpWidget(
        app(SettingsPage(runtime: runtime, watch: watch, host: host)),
      );
      await tester.pumpAndSettle();

      expect(find.text('关闭窗口时收进托盘'), findsNothing);
      expect(find.text('退出程序'), findsNothing);
    });

    testWidgets('quitting from the settings ends the app', (tester) async {
      final fake = FakeApi()..trayCap = true;
      RustLib.initMock(api: fake);
      final runtime = await bootRuntime();
      final watch = watchOf(fake);
      final host = HostController();
      addTearDown(host.dispose);
      await watch.load();
      await tester.pumpWidget(
        app(SettingsPage(runtime: runtime, watch: watch, host: host)),
      );
      await tester.pumpAndSettle();

      expect(find.text('关闭窗口时收进托盘'), findsOneWidget);

      await tester.tap(find.text('退出程序'));
      await tester.pumpAndSettle();

      expect(fake.calls, ['watch-settings', 'tray-remove', 'window-close']);
    });
  });
}
