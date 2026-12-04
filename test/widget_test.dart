// Boots the app against a fake Rust API: everything stays offline and no
// native library is loaded.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wifi_assistant/core/runtime.dart';
import 'package:wifi_assistant/src/rust/api.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/app.dart';

class FakeApi extends RustLibApi {
  @override
  Future<String> crateApiVersion() async => 'wifi_core 0.0.0-test';

  @override
  Future<void> crateApiCoreInit({required String dataDir}) async {}

  @override
  Future<PlatformCaps> crateApiPlatformCaps() async => const PlatformCaps(
    os: 'android',
    wifiNative: false,
    rawIcmp: false,
    savedProfiles: false,
    tray: false,
  );
}

Future<AppRuntime> bootRuntime() async {
  final runtime = AppRuntime(dataDirProvider: () async => Directory.systemTemp);
  await runtime.start();
  return runtime;
}

void main() {
  // The bridge keeps its initialized state in a singleton; reset it so every
  // test starts from a fresh mock.
  setUp(RustLib.dispose);

  testWidgets('shows the Rust version and platform facts once ready', (
    tester,
  ) async {
    RustLib.initMock(api: FakeApi());
    final runtime = await bootRuntime();
    expect(runtime.state, BootstrapState.ready);

    await tester.pumpWidget(WifiAssistantApp(runtime: runtime));
    await tester.pump();

    // "设备" is both the page title and the selected tab label.
    expect(find.text('设备'), findsNWidgets(2));
    expect(find.text('wifi_core 0.0.0-test'), findsOneWidget);
    expect(find.text('android'), findsOneWidget);
    expect(find.text('借用系统 ping'), findsOneWidget);
    expect(find.text('不可用'), findsNWidgets(2));
  });

  testWidgets('switches tabs on tap', (tester) async {
    RustLib.initMock(api: FakeApi());
    final runtime = await bootRuntime();
    await tester.pumpWidget(WifiAssistantApp(runtime: runtime));
    await tester.pump();

    await tester.tap(find.text('网络'));
    await tester.pumpAndSettle();

    expect(find.text('当前 WiFi 详情、信道分析、已保存网络'), findsOneWidget);
    expect(find.text('wifi_core 0.0.0-test'), findsNothing);
  });

  testWidgets('renders under a zh locale without crashing', (tester) async {
    // Regression guard: declared locales must be covered by localization
    // delegates, or a zh device gray-screens on launch.
    tester.view.platformDispatcher.localeTestValue = const Locale('zh');
    addTearDown(tester.view.platformDispatcher.clearLocaleTestValue);

    RustLib.initMock(api: FakeApi());
    final runtime = await bootRuntime();
    await tester.pumpWidget(WifiAssistantApp(runtime: runtime));
    await tester.pump();

    expect(tester.takeException(), isNull);
    expect(find.text('wifi_core 0.0.0-test'), findsOneWidget);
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
    await tester.pump();

    expect(find.text('Rust 核心启动失败'), findsOneWidget);
    expect(find.text('重试'), findsOneWidget);
  });
}
