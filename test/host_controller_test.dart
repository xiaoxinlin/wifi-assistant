import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:wifi_assistant/core/host_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';

import 'support/fake_api.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const channel = MethodChannel('wifi_assistant/window');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final windowCalls = <MethodCall>[];

  /// What the runner says to Dart on the window channel.
  void runnerSays(String method) {
    ServicesBinding.instance.channelBuffers.push(
      'wifi_assistant/window',
      const StandardMethodCodec().encodeMethodCall(MethodCall(method)),
      (ByteData? _) {},
    );
  }

  setUp(() {
    RustLib.dispose();
    windowCalls.clear();
    messenger.setMockMethodCallHandler(channel, (call) async {
      windowCalls.add(call);
      return null;
    });
  });

  tearDown(() {
    messenger.setMockMethodCallHandler(channel, null);
  });

  Future<(FakeApi, HostController)> started({required bool tray}) async {
    final fake = FakeApi();
    RustLib.initMock(api: fake);
    final host = HostController();
    addTearDown(host.dispose);
    await host.start(traySupported: tray);
    return (fake, host);
  }

  group('HostController', () {
    test('does nothing on a platform without a tray', () async {
      final (fake, host) = await started(tray: false);

      expect(host.hasTray, isFalse);
      expect(host.error, isNull);
      expect(fake.calls, isEmpty);
      expect(windowCalls, isEmpty);
    });

    test('the icon makes the close button hide the window', () async {
      final (fake, host) = await started(tray: true);

      expect(host.hasTray, isTrue);
      expect(fake.calls, ['tray-create', 'tray-events']);
      expect(windowCalls.single.method, 'setCloseToTray');
      expect(windowCalls.single.arguments, isTrue);
    });

    test(
      'an icon that cannot be created leaves the window closing for good',
      () async {
        final fake = FakeApi()..trayError = '系统拒绝了托盘图标';
        RustLib.initMock(api: fake);
        final host = HostController();
        addTearDown(host.dispose);

        await host.start(traySupported: true);

        expect(host.hasTray, isFalse);
        expect(host.error, '系统拒绝了托盘图标');
        expect(fake.calls, ['tray-create']);
        expect(windowCalls, isEmpty);
      },
    );

    test('starting again while the icon is there changes nothing', () async {
      final (fake, host) = await started(tray: true);

      await host.start(traySupported: true);

      expect(fake.calls, ['tray-create', 'tray-events']);
      expect(windowCalls, hasLength(1));
    });

    test('the icon brings a parked window back', () async {
      final (fake, host) = await started(tray: true);

      await host.hide();
      expect(host.isHidden, isTrue);
      expect(fake.calls, contains('window-hide'));

      fake.emitTool('tray-events', TrayEvent.showRequested);
      await pumpEventQueue();

      expect(host.isHidden, isFalse);
      expect(fake.calls.last, 'window-show');
    });

    test('hiding needs the icon', () async {
      final (fake, host) = await started(tray: false);

      await host.hide();

      expect(host.isHidden, isFalse);
      expect(fake.calls, isEmpty);
    });

    test('the first hide says where the window went, once', () async {
      final (fake, host) = await started(tray: true);

      runnerSays('hidden');
      await pumpEventQueue();

      expect(host.isHidden, isTrue);
      expect(fake.toolArgs['tray-notify'], {
        'title': 'WiFi 助手仍在后台运行',
        'body': '单击托盘图标打开窗口，右键可以选择退出。',
        'warning': false,
      });

      await host.show();
      runnerSays('hidden');
      await pumpEventQueue();

      expect(fake.calls.where((c) => c == 'tray-notify'), hasLength(1));
    });

    test('a balloon needs the icon', () async {
      final (fake, host) = await started(tray: false);

      await host.notify(title: '设备上线', body: 'iphone 上线了', warning: true);

      expect(fake.calls, isEmpty);
    });

    test('a balloon carries its text', () async {
      final (fake, host) = await started(tray: true);

      await host.notify(title: '设备上线', body: 'iphone 上线了', warning: true);

      expect(fake.toolArgs['tray-notify'], {
        'title': '设备上线',
        'body': 'iphone 上线了',
        'warning': true,
      });
    });

    test('quitting from the tray stops background work first', () async {
      final (fake, host) = await started(tray: true);
      host.onBeforeExit = () async => fake.calls.add('before-exit');

      fake.emitTool('tray-events', TrayEvent.quitRequested);
      await pumpEventQueue();

      expect(fake.calls, [
        'tray-create',
        'tray-events',
        'before-exit',
        'tray-remove',
        'window-close',
      ]);
      // The close button must end the app again before the window is asked
      // to close, or it would only be parked.
      expect(windowCalls.map((c) => (c.method, c.arguments)), [
        ('setCloseToTray', true),
        ('setCloseToTray', false),
      ]);
      expect(host.hasTray, isFalse);
    });

    test('without an icon quitting only closes the window', () async {
      final (fake, host) = await started(tray: false);

      await host.quit();

      expect(fake.calls, ['tray-remove', 'window-close']);
      expect(windowCalls, isEmpty);
    });
  });
}
