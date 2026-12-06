// Boots the app against a fake Rust API: everything stays offline and no
// native library is loaded.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wifi_assistant/core/runtime.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/app.dart';

import 'support/fake_api.dart';

Future<AppRuntime> bootRuntime() async {
  final runtime = AppRuntime(dataDirProvider: () async => Directory.systemTemp);
  await runtime.start();
  return runtime;
}

void main() {
  // The bridge keeps its initialized state in a singleton; reset it so every
  // test starts from a fresh mock.
  setUp(RustLib.dispose);

  testWidgets('shows the devices of the first sweep once ready', (
    tester,
  ) async {
    final fake = FakeApi();
    fake.interfaces = const [
      NetInterface(
        name: 'WLAN',
        ipv4: '192.168.1.8',
        prefix: 24,
        gateway: '192.168.1.1',
        isWifi: true,
        mac: 'AA:BB:CC:DD:EE:FF',
      ),
    ];
    fake.nextScan = [
      started(254),
      found(lanDevice('192.168.1.1', gateway: true, vendor: 'TP-LINK')),
      found(lanDevice('192.168.1.8', self: true, hostname: 'MYPC')),
      finished(2),
    ];
    RustLib.initMock(api: fake);
    final runtime = await bootRuntime();
    expect(runtime.state, BootstrapState.ready);

    await tester.pumpWidget(WifiAssistantApp(runtime: runtime));
    await tester.pumpAndSettle();

    // "设备" is both the page title and the selected tab label.
    expect(find.text('设备'), findsNWidgets(2));
    expect(find.text('192.168.1.8/24'), findsOneWidget);
    expect(find.text('网关 192.168.1.1 · AA:BB:CC:DD:EE:FF'), findsOneWidget);
    expect(find.text('TP-LINK'), findsOneWidget);
    expect(find.text('本机'), findsOneWidget);
    // The watch settings are read once the core is up, the share starts
    // following what moves, and the first sweep follows.
    expect(fake.calls, containsAllInOrder(['watch-settings', 'scan']));
    expect(fake.calls, containsAll(['transfer-events', 'transfer-info']));
  });

  testWidgets('switches tabs on tap', (tester) async {
    final fake = FakeApi();
    fake.nextScan = [finished(0)];
    RustLib.initMock(api: fake);
    final runtime = await bootRuntime();
    await tester.pumpWidget(WifiAssistantApp(runtime: runtime));
    await tester.pumpAndSettle();

    await tester.tap(find.text('网络'));
    await tester.pumpAndSettle();
    expect(find.text('当前连接'), findsOneWidget);
    expect(find.text('信道分析'), findsOneWidget);
    expect(find.text('二维码'), findsOneWidget);
    expect(find.text('已保存网络'), findsOneWidget);

    await tester.tap(find.text('互传'));
    await tester.pumpAndSettle();
    expect(find.text('开启互传'), findsOneWidget);

    await tester.tap(find.text('设置'));
    await tester.pumpAndSettle();
    expect(find.text('wifi_core 0.0.0-test'), findsOneWidget);
    expect(find.text('借用系统 ping'), findsOneWidget);
    expect(find.text('不可用'), findsNWidgets(2));
  });

  testWidgets('renders under a zh locale without crashing', (tester) async {
    // Regression guard: declared locales must be covered by localization
    // delegates, or a zh device gray-screens on launch.
    tester.view.platformDispatcher.localeTestValue = const Locale('zh');
    addTearDown(tester.view.platformDispatcher.clearLocaleTestValue);

    final fake = FakeApi();
    fake.nextScan = [finished(0)];
    RustLib.initMock(api: fake);
    final runtime = await bootRuntime();
    await tester.pumpWidget(WifiAssistantApp(runtime: runtime));
    await tester.pumpAndSettle();

    expect(tester.takeException(), isNull);
    expect(find.text('没有发现其他设备'), findsOneWidget);
  });

  testWidgets('shows a retry button when the core fails to start', (
    tester,
  ) async {
    // The bridge itself is fine; the failure comes from the data directory,
    // so this exercises the error path rather than a missing dll.
    RustLib.initMock(api: FakeApi());
    final runtime = AppRuntime(
      dataDirProvider: () async => throw StateError('no directory'),
    );
    await runtime.start();
    expect(runtime.state, BootstrapState.failed);

    await tester.pumpWidget(WifiAssistantApp(runtime: runtime));
    await tester.pumpAndSettle();

    expect(find.text('Rust 核心启动失败'), findsOneWidget);
    expect(find.text('重试'), findsOneWidget);
  });
}
