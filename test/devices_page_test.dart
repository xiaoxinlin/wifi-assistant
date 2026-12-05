import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wifi_assistant/core/devices_controller.dart';
import 'package:wifi_assistant/core/runtime.dart';
import 'package:wifi_assistant/core/watch_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/pages/device_detail_page.dart';
import 'package:wifi_assistant/ui/pages/devices_page.dart';

import 'support/fake_api.dart';

void main() {
  setUp(RustLib.dispose);

  Future<AppRuntime> bootRuntime() async {
    final runtime = AppRuntime(
      dataDirProvider: () async => Directory.systemTemp,
    );
    await runtime.start();
    addTearDown(runtime.dispose);
    return runtime;
  }

  /// A controller whose first sweep found the gateway, this machine, a phone,
  /// and whose store remembers an offline device.
  Future<(FakeApi, DevicesController)> scanned(WidgetTester tester) async {
    final phone = lanDevice(
      '192.168.1.9',
      mac: 'AA:00:00:00:00:09',
      vendor: 'Apple',
      hostname: 'iphone',
      type: DeviceType.phone,
      rttMs: 3,
    );
    final router = lanDevice(
      '192.168.1.1',
      mac: 'BB:00:00:00:00:01',
      gateway: true,
      vendor: 'TP-LINK',
      hostname: 'TL-WDR7660',
      type: DeviceType.router,
      rttMs: 1,
    );
    final fake = FakeApi()
      ..interfaces = const [
        NetInterface(
          name: 'WLAN',
          ipv4: '192.168.1.8',
          prefix: 24,
          gateway: '192.168.1.1',
          isWifi: true,
          mac: 'AA:BB:CC:DD:EE:FF',
        ),
      ]
      ..known = [
        knownDevice(phone.id, ip: phone.ipv4, type: DeviceType.phone),
        knownDevice('AA:00:00:00:00:77', ip: '192.168.1.77'),
      ]
      ..nextScan = [
        started(254),
        found(router),
        found(
          lanDevice(
            '192.168.1.8',
            self: true,
            hostname: 'MYPC',
            type: DeviceType.computer,
          ),
        ),
        found(phone),
        finished(3),
      ];
    RustLib.initMock(api: fake);
    final controller = DevicesController();
    addTearDown(controller.dispose);
    await controller.load();
    await controller.scan();
    await tester.pump();
    return (fake, controller);
  }

  /// A tall window, so a whole detail page fits without scrolling.
  void tallWindow(WidgetTester tester) {
    tester.view.physicalSize = const Size(1000, 2400);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
  }

  Widget host(AppRuntime runtime, DevicesController controller) => MaterialApp(
    theme: ThemeData(useMaterial3: true),
    home: DevicesPage(
      runtime: runtime,
      devices: controller,
      watch: WatchController(),
    ),
  );

  testWidgets('shows the network, the sweep result and every device', (
    tester,
  ) async {
    tallWindow(tester);
    final (_, controller) = await scanned(tester);
    final runtime = await bootRuntime();
    await tester.pumpWidget(host(runtime, controller));
    await tester.pumpAndSettle();

    expect(find.text('WLAN'), findsOneWidget);
    expect(find.text('192.168.1.8/24'), findsOneWidget);
    expect(find.text('网关 192.168.1.1 · AA:BB:CC:DD:EE:FF'), findsOneWidget);
    expect(find.textContaining('发现 3 台设备'), findsOneWidget);

    expect(find.text('TL-WDR7660'), findsOneWidget);
    expect(find.text('本机'), findsOneWidget);
    expect(find.text('iphone'), findsOneWidget);
    expect(find.text('Apple · 192.168.1.9'), findsOneWidget);
    expect(find.text('3 ms'), findsOneWidget);
    expect(find.text('在线 · 3'), findsOneWidget);
    expect(find.text('离线 · 1'), findsOneWidget);
    expect(find.textContaining('192.168.1.77'), findsOneWidget);
    expect(find.text('全部 4'), findsOneWidget);
  });

  testWidgets('filter chips narrow the list', (tester) async {
    final (_, controller) = await scanned(tester);
    final runtime = await bootRuntime();
    await tester.pumpWidget(host(runtime, controller));
    await tester.pumpAndSettle();

    await tester.tap(find.text('离线 1'));
    await tester.pumpAndSettle();
    expect(find.textContaining('192.168.1.77'), findsOneWidget);
    expect(find.text('iphone'), findsNothing);

    // The gateway and this machine are never strangers.
    await tester.tap(find.text('陌生 1'));
    await tester.pumpAndSettle();
    expect(find.text('iphone'), findsOneWidget);
    expect(find.textContaining('192.168.1.77'), findsNothing);
  });

  testWidgets('a failed sweep shows its reason', (tester) async {
    final fake = FakeApi()..nextScan = [failed('没有可用的 IPv4 网络，请先连接到网络')];
    RustLib.initMock(api: fake);
    final controller = DevicesController();
    addTearDown(controller.dispose);
    await controller.load();
    final runtime = await bootRuntime();

    await tester.pumpWidget(host(runtime, controller));
    await tester.pump();
    final sweep = controller.scan();
    await tester.pump();
    await sweep;
    await tester.pumpAndSettle();

    expect(find.text('没有可用的 IPv4 网络，请先连接到网络'), findsOneWidget);
    expect(find.text('没有发现其他设备'), findsOneWidget);
  });

  testWidgets('the detail page labels a device and the list follows', (
    tester,
  ) async {
    tallWindow(tester);

    final (fake, controller) = await scanned(tester);
    final runtime = await bootRuntime();
    await tester.pumpWidget(host(runtime, controller));
    await tester.pumpAndSettle();

    await tester.tap(find.text('iphone'));
    await tester.pumpAndSettle();
    expect(find.text('设备详情'), findsOneWidget);
    expect(find.text('AA:00:00:00:00:09'), findsOneWidget);
    expect(find.text('回应 Ping'), findsOneWidget);
    expect(find.text('未发现开放端口或服务'), findsOneWidget);

    await tester.enterText(find.widgetWithText(TextField, '别名'), '我的手机');
    await tester.tap(find.text('这是我的设备'));
    await tester.pump();
    await tester.tap(find.text('保存'));
    await tester.pumpAndSettle();

    final record = fake.known.firstWhere((d) => d.id == 'AA:00:00:00:00:09');
    expect(record.meta.alias, '我的手机');
    expect(record.meta.known, isTrue);
    expect(find.text('已保存'), findsOneWidget);

    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('我的手机'), findsOneWidget);
    expect(find.text('我的'), findsOneWidget);
  });

  testWidgets('forgetting a device removes its record', (tester) async {
    tallWindow(tester);
    final (fake, controller) = await scanned(tester);
    final runtime = await bootRuntime();
    await tester.pumpWidget(host(runtime, controller));
    await tester.pumpAndSettle();

    await tester.tap(find.textContaining('192.168.1.77'));
    await tester.pumpAndSettle();
    expect(find.byType(DeviceDetailPage), findsOneWidget);

    await tester.tap(find.text('忘记此设备'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('忘记'));
    await tester.pumpAndSettle();

    expect(find.byType(DeviceDetailPage), findsNothing);
    expect(find.textContaining('192.168.1.77'), findsNothing);
    expect(fake.known.map((d) => d.id), isNot(contains('AA:00:00:00:00:77')));
  });
}
