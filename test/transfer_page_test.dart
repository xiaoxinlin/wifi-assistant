import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:wifi_assistant/core/devices_controller.dart';
import 'package:wifi_assistant/core/transfer_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/pages/transfer_page.dart';

import 'support/fake_api.dart';

void main() {
  setUp(RustLib.dispose);

  const url = 'http://192.168.1.8:8321/s/0123456789abcdef';

  /// Shows the share page on a tall window, on a machine whose address is
  /// known (`lan` false leaves it without one).
  Future<(FakeApi, TransferController)> pumpPage(
    WidgetTester tester,
    FakeApi fake, {
    bool lan = true,
  }) async {
    fake.interfaces = [
      if (lan)
        const NetInterface(
          name: 'WLAN',
          ipv4: '192.168.1.8',
          prefix: 24,
          gateway: '192.168.1.1',
          isWifi: true,
          mac: 'AA:BB:CC:DD:EE:FF',
        ),
    ];
    RustLib.initMock(api: fake);
    tester.view.physicalSize = const Size(1100, 2200);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final share = TransferController(
      downloadsDirectory: () async => Directory.systemTemp,
    );
    final devices = DevicesController();
    addTearDown(share.dispose);
    addTearDown(devices.dispose);
    await share.load();
    await devices.load();
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(useMaterial3: true),
        home: TransferPage(transfer: share, devices: devices),
      ),
    );
    await tester.pumpAndSettle();
    return (fake, share);
  }

  /// Answers the clipboard with [text]; what was copied is collected.
  void clipboard(WidgetTester tester, {String? text, List<String>? copied}) {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        switch (call.method) {
          case 'Clipboard.getData':
            return text == null ? null : {'text': text};
          case 'Clipboard.setData':
            copied?.add((call.arguments as Map)['text'] as String);
        }
        return null;
      },
    );
    addTearDown(() {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      );
    });
  }

  /// Types [text] into the page's only field and presses its send button.
  Future<void> send(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.pump();
    await tester.tap(find.byTooltip('发送'));
    await tester.pumpAndSettle();
  }

  testWidgets('before sharing it says what to do and offers to start', (
    tester,
  ) async {
    final fake = FakeApi();
    await pumpPage(tester, fake);

    expect(find.text('要发送的文件'), findsOneWidget);
    expect(find.text('还没有选择文件。对方也能直接把文件发到这台设备。'), findsOneWidget);
    expect(find.text('开启互传'), findsOneWidget);
    expect(find.byType(QrImageView), findsNothing);
    expect(
      find.text('文字'),
      findsNothing,
      reason: 'text moves only while sharing',
    );

    await tester.tap(find.text('开启互传'));
    await tester.pumpAndSettle();
    expect(fake.toolArgs['transfer-start']?['host'], '192.168.1.8');
    expect(find.text(url), findsOneWidget);
  });

  testWidgets('without a network there is nothing to start', (tester) async {
    final fake = FakeApi();
    await pumpPage(tester, fake, lan: false);

    expect(find.text('没有可用的局域网连接，连上 WiFi 或网线后再试。'), findsOneWidget);
    final button = tester.widget<FilledButton>(
      find.ancestor(
        of: find.text('开启互传'),
        matching: find.byWidgetPredicate((w) => w is FilledButton),
      ),
    );
    expect(button.onPressed, isNull);
  });

  testWidgets(
    'while sharing the link is a QR code and the texts move both ways',
    (tester) async {
      final copied = <String>[];
      clipboard(tester, copied: copied);
      final fake = FakeApi();
      final (_, share) = await pumpPage(tester, fake);
      await share.start('192.168.1.8');
      await tester.pumpAndSettle();

      expect(find.byType(QrImageView), findsOneWidget);
      expect(find.text('关闭互传'), findsOneWidget);
      expect(find.text('没有正在传输的文件'), findsOneWidget);
      expect(find.text('已发送到手机的文字'), findsOneWidget);
      expect(find.text('还没有发过文字。'), findsOneWidget);
      expect(find.text('还没有收到文字。'), findsOneWidget);

      await tester.tap(find.text('复制链接'));
      await tester.pumpAndSettle();
      expect(copied, [url]);
      // The message goes before another one can be shown.
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();

      await send(tester, 'https://example.com');
      expect(fake.toolArgs['transfer-add-text'], {
        'text': 'https://example.com',
      });
      expect(find.text('https://example.com'), findsOneWidget);
      expect(find.text('还没有发过文字。'), findsNothing);

      // Sending the same piece again is refused without a fuss.
      await send(tester, 'https://example.com');
      expect(find.text('和上一条相同，没有重复发送'), findsOneWidget);
      expect(find.text('https://example.com'), findsOneWidget);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();

      fake.emitTool('transfer-events', noteOf('验证码 246810'));
      await tester.pumpAndSettle();
      expect(find.text('验证码 246810'), findsOneWidget);
      expect(find.text('还没有收到文字。'), findsNothing);

      await tester.tap(find.byTooltip('复制').last);
      await tester.pumpAndSettle();
      expect(copied.last, '验证码 246810');
      expect(find.text('已复制'), findsOneWidget);
    },
  );

  testWidgets('whatever is on the clipboard goes out at once', (tester) async {
    clipboard(tester, text: '  取件码 8-3-2041  ');
    final fake = FakeApi();
    final (_, share) = await pumpPage(tester, fake);
    await share.start('192.168.1.8');
    await tester.pumpAndSettle();

    await tester.tap(find.text('粘贴并发送'));
    await tester.pumpAndSettle();
    expect(fake.transferShared, ['取件码 8-3-2041']);
    expect(find.text('取件码 8-3-2041'), findsOneWidget);
  });

  testWidgets('files in motion and what came of them are listed', (
    tester,
  ) async {
    final fake = FakeApi();
    final (_, share) = await pumpPage(tester, fake);
    await share.start('192.168.1.8');
    await tester.pumpAndSettle();

    fake.emitTool(
      'transfer-events',
      transferOf(TransferKind.started, 'a.txt', total: 100),
    );
    fake.emitTool(
      'transfer-events',
      transferOf(TransferKind.progress, 'a.txt', bytes: 45),
    );
    fake.emitTool(
      'transfer-events',
      transferOf(
        TransferKind.failed,
        'b.jpg',
        direction: TransferDirection.receive,
        bytes: 12,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('正在发送 a.txt'), findsOneWidget);
    expect(find.text('45 B / 100 B · 45%'), findsOneWidget);
    expect(find.text('接收失败 b.jpg'), findsOneWidget);
    expect(find.text('12 B'), findsOneWidget);

    await tester.tap(find.text('关闭互传'));
    await tester.pumpAndSettle();
    expect(fake.calls.last, 'transfer-stop');
    expect(find.byType(QrImageView), findsNothing);
    expect(find.text('开启互传'), findsOneWidget);
    expect(
      find.text('接收失败 b.jpg'),
      findsOneWidget,
      reason: 'the history stays',
    );
  });

  testWidgets('a share that cannot start says why', (tester) async {
    final fake = FakeApi()..transferError = '无法监听 192.168.1.8:8321';
    await pumpPage(tester, fake);

    await tester.tap(find.text('开启互传'));
    await tester.pumpAndSettle();
    expect(find.text('无法监听 192.168.1.8:8321'), findsOneWidget);
    expect(find.text('开启互传'), findsOneWidget);

    await tester.tap(find.byTooltip('关闭'));
    await tester.pumpAndSettle();
    expect(find.text('无法监听 192.168.1.8:8321'), findsNothing);
  });

  testWidgets('picked files are listed with their size and can be dropped', (
    tester,
  ) async {
    final fake = FakeApi();
    final (_, share) = await pumpPage(tester, fake);
    await share.start('192.168.1.8');
    await tester.pumpAndSettle();
    fake.pickedFiles = [r'C:\Users\me\a.txt'];

    await tester.tap(find.text('添加文件'));
    await tester.pumpAndSettle();
    expect(find.text('a.txt'), findsOneWidget);
    expect(find.text('3 B'), findsOneWidget);
    expect(find.text('要发送的文件 · 1 个 · 共 3 B'), findsOneWidget);

    await tester.tap(find.byTooltip('移除'));
    await tester.pumpAndSettle();
    expect(find.text('a.txt'), findsNothing);
    expect(find.text('还没有选择文件。对方也能直接把文件发到这台设备。'), findsOneWidget);
  });
}
