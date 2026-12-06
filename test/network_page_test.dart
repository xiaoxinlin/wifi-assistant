import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:wifi_assistant/core/host_controller.dart';
import 'package:wifi_assistant/core/network_controller.dart';
import 'package:wifi_assistant/core/qr_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/charts/channel_chart.dart';
import 'package:wifi_assistant/ui/pages/network_page.dart';
import 'package:wifi_assistant/ui/wifi_format.dart';

import 'support/fake_api.dart';

void main() {
  setUp(RustLib.dispose);

  Future<(FakeApi, NetworkController)> loaded(FakeApi fake) async {
    RustLib.initMock(api: fake);
    final network = NetworkController();
    addTearDown(network.dispose);
    await network.load();
    return (fake, network);
  }

  group('NetworkController', () {
    test('reads the connection and the saved profiles', () async {
      final fake = FakeApi()
        ..connection = wifiConnectionFixture()
        ..profiles = [
          SavedProfile(
            ssid: 'xiaonan',
            auth: 'WPA2-Personal',
            cipher: 'AES',
            open: false,
            hidden: false,
            key: 'secret',
            qrPayload: 'WIFI:T:WPA;S:xiaonan;P:secret;;',
          ),
        ];
      final (_, network) = await loaded(fake);

      expect(network.connection?.ssid, 'xiaonan');
      expect(network.profiles.single.key, 'secret');
      expect(network.profilesError, isNull);
    });

    test('a missing adapter is reported, not thrown', () async {
      final (_, network) = await loaded(FakeApi());
      expect(network.connection, isNull);
      expect(network.connectionError, 'Wi-Fi 没有连接到网络');
    });

    test('signal samples pile up, capped, and stop on request', () async {
      final fake = FakeApi()..connection = wifiConnectionFixture();
      final (_, network) = await loaded(fake);

      await network.startSampling();
      expect(network.isSampling, isTrue);
      for (var i = 0; i < NetworkController.maxSamples + 10; i++) {
        fake.samples.add(sampleOf(i * 1000, 60 + i % 20));
      }
      await pumpEventQueue();
      expect(
        network.samples.length,
        NetworkController.maxSamples,
        reason: 'older samples fall off',
      );
      expect(network.samples.last.atMs.toInt(), 189 * 1000);

      await network.stopSampling();
      expect(network.isSampling, isFalse);
      expect(fake.calls, ['wifi-signal', 'wifi-signal-stop']);
    });

    test('scan results and failures are kept apart', () async {
      final result = ScanResult(
        networks: [ap('a', 1, 70), ap('b', 6, 50)],
        plans: [
          planOf('2.4G', {1: 42, 6: 30}, 11),
        ],
        durationMs: BigInt.from(3800),
      );
      final fake = FakeApi()..scanResult = result;
      final (_, network) = await loaded(fake);

      await network.scan();
      expect(network.scanResult?.networks.length, 2);
      expect(network.scanError, isNull);
      expect(network.isScanning, isFalse);

      fake
        ..scanError = 'WLAN AutoConfig 服务没有运行'
        ..scanResult = null;
      await network.scan();
      expect(
        network.scanResult?.networks.length,
        2,
        reason: 'the previous result stays',
      );
      expect(network.scanError, 'WLAN AutoConfig 服务没有运行');
      expect(fake.calls, ['wifi-scan', 'wifi-scan']);
    });
  });

  group('QrController', () {
    Future<(FakeApi, QrController)> made(
      FakeApi fake, {
      Future<void> Function()? onJoined,
    }) async {
      RustLib.initMock(api: fake);
      final qr = QrController(onJoined: onJoined);
      addTearDown(qr.dispose);
      return (fake, qr);
    }

    test('every code of a picture is read once one is picked', () async {
      final (fake, qr) = await made(
        FakeApi()
          ..pickedImage = r'C:\pics\code.png'
          ..qrReadings = [wifiCode('xiaonan', 'secret')],
      );

      await qr.readPicture();
      expect(fake.calls, ['pick-image', 'qr-read']);
      expect(fake.toolArgs['qr-read'], {'path': r'C:\pics\code.png'});
      expect(qr.readings.single.wifi?.ssid, 'xiaonan');
      expect(qr.readError, isNull);
      expect(qr.isReading, isFalse);

      // A dialog closed without a pick reads nothing.
      fake
        ..pickedImage = null
        ..calls.clear();
      await qr.readPicture();
      expect(fake.calls, ['pick-image']);
      expect(qr.readings, hasLength(1), reason: 'the previous read stays');
    });

    test(
      'a picture without a code, and a clipboard without a picture, say so',
      () async {
        final (fake, qr) = await made(
          FakeApi()..pickedImage = r'C:\pics\blank.png',
        );

        await qr.readPicture();
        expect(qr.readings, isEmpty);
        expect(qr.readError, '这张图片里没有二维码');

        fake.qrError = '剪贴板里没有图片';
        await qr.readClipboard();
        expect(fake.calls.last, 'qr-clipboard');
        expect(qr.readings, isEmpty);
        expect(qr.readError, '剪贴板里没有图片');
      },
    );

    test('codes that name no network are handed back as they are', () async {
      final (fake, qr) = await made(
        FakeApi()
          ..qrReadings = [
            QrReading(payload: 'https://example.com', wifi: null),
            wifiCode('Guest', ''),
          ],
      );

      await qr.readClipboard();
      expect(qr.readings.map((r) => r.payload), [
        'https://example.com',
        'WIFI:T:WPA;S:Guest;P:;;',
      ]);
      expect(qr.readings.first.wifi, isNull);
    });

    test(
      'joins the network a code names and has the Wi-Fi page re-read',
      () async {
        var refreshed = 0;
        final (fake, qr) = await made(
          FakeApi()
            ..qrReadings = [wifiCode('xiaonan', 'secret', hidden: true)]
            ..joined = wifiConnectionFixture(),
          onJoined: () async => refreshed++,
        );
        await qr.readClipboard();
        final wifi = qr.readings.single.wifi!;

        await qr.join(wifi);
        expect(fake.toolArgs['wifi-join'], {
          'ssid': 'xiaonan',
          'password': 'secret',
          'hidden': true,
        });
        expect(qr.joined, 'xiaonan');
        expect(qr.joinError, isNull);
        expect(qr.isJoining, isFalse);
        expect(qr.target, wifi);
        expect(refreshed, 1);
      },
    );

    test(
      'an open network is joined without the key its code carries',
      () async {
        final (fake, qr) = await made(
          FakeApi()..joined = wifiConnectionFixture(ssid: 'Guest'),
        );

        await qr.join(
          WifiQr(
            ssid: 'Guest',
            auth: 'nopass',
            password: 'whatever',
            hidden: false,
          ),
        );
        expect(fake.toolArgs['wifi-join'], {
          'ssid': 'Guest',
          'password': '',
          'hidden': false,
        });
      },
    );

    test(
      'a join that fails says why and leaves the Wi-Fi page alone',
      () async {
        var refreshed = 0;
        final (fake, qr) = await made(
          FakeApi(),
          onJoined: () async => refreshed++,
        );

        await qr.join(wifiCode('xiaonan', 'wrong').wifi!);
        expect(qr.joined, isNull);
        expect(qr.joinError, '20 秒内没有连上：请确认密码正确、信号可用');
        expect(refreshed, 0);

        fake.joinError = 'Wi-Fi 没有连接到网络';
        await qr.join(wifiCode('xiaonan', 'secret').wifi!);
        expect(qr.joinError, 'Wi-Fi 没有连接到网络');
      },
    );

    test('a new read forgets how the last join went', () async {
      final (fake, qr) = await made(
        FakeApi()
          ..joined = wifiConnectionFixture()
          ..qrReadings = [wifiCode('xiaonan', 'secret')],
      );
      await qr.readClipboard();
      await qr.join(qr.readings.single.wifi!);
      expect(qr.joined, 'xiaonan');

      fake.qrError = '剪贴板里没有图片';
      await qr.readClipboard();
      expect(qr.joined, isNull);
      expect(qr.target, isNull);
      expect(qr.readings, isEmpty);
    });

    test(
      'the code for a network that is typed in is written on request',
      () async {
        final (_, qr) = await made(FakeApi());

        final payload = await qr.payload(
          ssid: 'demo',
          password: 'demo-pass-123',
          hidden: true,
        );
        expect(payload, 'WIFI:T:WPA;S:demo;P:demo-pass-123;H:true;;');

        await expectLater(
          qr.payload(ssid: '', password: '', hidden: false),
          throwsA(predicate((Object e) => e == '网络名不能为空')),
        );
      },
    );
  });

  group('formatting', () {
    test('rates, bands and protocols read naturally', () {
      expect(rateLabel(866700), '866.7 Mbps');
      expect(rateLabel(1000000), '1 Gbps');
      expect(rateLabel(54000), '54 Mbps');
      expect(rateLabel(999), '999 Kbps');
      expect(bandLabel('5G'), '5 GHz');
      expect(phyLabel('ax'), '802.11ax');
      expect(signalWord(82), '极好');
      expect(signalWord(20), '较弱');
      final connection = wifiConnectionFixture();
      expect(channelLabel(connection), '5 GHz · 信道 153 (5765 MHz)');
    });

    test('signal statistics ignore disconnected samples', () {
      final stats = signalStats([
        sampleOf(0, 50),
        sampleOf(1000, 30, connected: false),
        sampleOf(2000, 70),
      ]);
      expect(stats.current, 70);
      expect(stats.average, closeTo(60, 0.001));
      expect(stats.lowest, 50);
      expect(signalStats(const []).current, 0);
    });

    test('the security a QR code spells reads in words', () {
      expect(authLabel('WPA'), 'WPA/WPA2');
      expect(authLabel('nopass'), '开放网络');
      expect(authLabel('WEP'), 'WEP');
      expect(authLabel('WPA2'), 'WPA2');
      expect(authLabel('sae'), 'WPA3');
      expect(authLabel('Enterprise'), 'Enterprise');
    });
  });

  group('NetworkPage', () {
    Future<(FakeApi, NetworkController)> pumpPage(
      WidgetTester tester,
      FakeApi fake,
    ) async {
      final (fake2, network) = await loaded(fake);
      final qr = QrController();
      addTearDown(qr.dispose);
      final host = HostController();
      addTearDown(host.dispose);
      await tester.pumpWidget(
        MaterialApp(
          theme: ThemeData(useMaterial3: true),
          home: NetworkPage(network: network, qr: qr, host: host),
        ),
      );
      await tester.pumpAndSettle();
      return (fake2, network);
    }

    /// Opens the network page on its QR tab, on a window of `size`.
    Future<(FakeApi, NetworkController, QrController)> pumpQr(
      WidgetTester tester,
      FakeApi fake, {
      bool canJoin = true,
      Size size = const Size(1100, 2200),
    }) async {
      final (fake2, network) = await loaded(fake);
      final qr = QrController(onJoined: network.load);
      addTearDown(qr.dispose);
      final host = HostController();
      addTearDown(host.dispose);
      tester.view.physicalSize = size;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: ThemeData(useMaterial3: true),
          home: NetworkPage(
            network: network,
            qr: qr,
            host: host,
            canJoin: canJoin,
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(Tab, '二维码'));
      await tester.pumpAndSettle();
      return (fake2, network, qr);
    }

    testWidgets('the connection tab shows the link and its details', (
      tester,
    ) async {
      await pumpPage(tester, FakeApi()..connection = wifiConnectionFixture());

      expect(
        find.text('xiaonan'),
        findsNWidgets(2),
        reason: 'the card and the profile row',
      );
      expect(find.text('极好 · 信号 82% · -59 dBm'), findsOneWidget);
      expect(
        find.text('5 GHz · 信道 153 (5765 MHz) · 866.7 Mbps'),
        findsOneWidget,
      );
      expect(find.text('BSSID'), findsOneWidget);
      expect(find.text('74:05:A5:D7:91:EE'), findsOneWidget);
      expect(find.text('802.11ax'), findsOneWidget);
      expect(find.text('接收 866.7 Mbps · 发送 780 Mbps'), findsOneWidget);
      expect(find.text('WPA2-Personal · AES'), findsOneWidget);
      expect(find.text('记录信号'), findsOneWidget);
    });

    testWidgets('the signal curve follows the samples and the button pauses', (
      tester,
    ) async {
      final fake = FakeApi()..connection = wifiConnectionFixture();
      final (_, network) = await pumpPage(tester, fake);

      await tester.tap(find.text('记录信号'));
      await tester.pump();
      fake.samples.add(sampleOf(1000, 80));
      await tester.pump();
      expect(find.textContaining('当前 80%'), findsOneWidget);

      await tester.tap(find.text('暂停记录'));
      await tester.pumpAndSettle();
      expect(network.isSampling, isFalse);
      expect(fake.calls, ['wifi-signal', 'wifi-signal-stop']);
    });

    testWidgets('a disconnected adapter says so and offers to retry', (
      tester,
    ) async {
      final fake = FakeApi();
      await pumpPage(tester, fake);
      expect(find.text('Wi-Fi 没有连接到网络'), findsOneWidget);

      fake.connection = wifiConnectionFixture();
      await tester.tap(find.text('重新检测'));
      await tester.pumpAndSettle();
      expect(
        find.text('xiaonan'),
        findsNWidgets(2),
        reason: 'the card and the profile row',
      );
    });

    testWidgets('the channels tab lists the scan and its advice', (
      tester,
    ) async {
      final fake = FakeApi()
        ..connection = wifiConnectionFixture()
        ..scanResult = ScanResult(
          networks: [
            ap('xiaonan', 153, 90, band: '5G', hasProfile: true),
            ap('neighbour', 1, 60),
          ],
          plans: [
            planOf('2.4G', {1: 36, 6: 0, 11: 0}, 6),
            planOf('5G', {36: 0, 153: 54}, 36),
          ],
          durationMs: BigInt.from(3800),
        );
      await pumpPage(tester, fake);

      await tester.tap(find.text('信道分析'));
      await tester.pumpAndSettle();
      expect(find.text('点「扫描」查看周围的网络和信道占用，需要几秒钟。'), findsOneWidget);
      await tester.tap(find.text('扫描'));
      await tester.pumpAndSettle();

      expect(find.text('2.4 GHz · 1 个网络'), findsOneWidget);
      // Once as advice, once in the chart legend.
      expect(find.text('推荐信道 6'), findsNWidgets(2));
      expect(find.text('5 GHz · 1 个网络'), findsOneWidget);
      expect(find.text('当前使用信道 153，已是最佳选择'), findsNothing);
      expect(find.text('推荐信道 36（当前使用 153）'), findsOneWidget);
      expect(find.text('当前信道 153'), findsOneWidget);
      expect(find.text('当前信道 1'), findsNothing, reason: 'not in that band');
      expect(find.text('neighbour'), findsOneWidget);
      expect(find.text('xiaonan'), findsOneWidget);
      expect(find.byType(ChannelChart), findsNWidgets(2));
    });

    testWidgets('saved profiles reveal, copy and encode their key', (
      tester,
    ) async {
      final copied = <String>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied.add((call.arguments as Map)['text'] as String);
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
      final fake = FakeApi()
        ..profiles = [
          SavedProfile(
            ssid: 'xiaonan',
            auth: 'WPA2-Personal',
            cipher: 'AES',
            open: false,
            hidden: false,
            key: 'secret',
            qrPayload: 'WIFI:T:WPA;S:xiaonan;P:secret;;',
          ),
          const SavedProfile(
            ssid: 'Guest',
            auth: '开放',
            cipher: '无',
            open: true,
            hidden: false,
            key: null,
            qrPayload: 'WIFI:T:nopass;S:Guest;P:;;',
          ),
        ];
      await pumpPage(tester, fake);
      await tester.tap(find.text('已保存网络'));
      await tester.pumpAndSettle();

      expect(find.text('xiaonan'), findsOneWidget);
      expect(find.text('Guest'), findsOneWidget);
      expect(find.text('••••••'), findsNothing, reason: 'collapsed by default');

      await tester.tap(find.text('xiaonan'));
      await tester.pumpAndSettle();
      expect(find.text('••••••'), findsOneWidget);
      expect(find.text('secret'), findsNothing);

      await tester.tap(find.byTooltip('显示密码'));
      await tester.pumpAndSettle();
      expect(find.text('secret'), findsOneWidget);

      await tester.tap(find.byTooltip('复制密码'));
      await tester.pumpAndSettle();
      expect(copied, ['secret']);
      expect(find.text('密码已复制'), findsOneWidget);

      expect(find.byType(QrImageView), findsOneWidget);
    });

    testWidgets('a code on the clipboard shows its network and joins it', (
      tester,
    ) async {
      final copied = <String>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied.add((call.arguments as Map)['text'] as String);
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
      final fake = FakeApi()
        ..qrReadings = [wifiCode('xiaonan', 'secret', hidden: true)]
        ..joined = wifiConnectionFixture();
      final (_, network, qr) = await pumpQr(tester, fake);

      expect(find.text('连接此网络'), findsNothing, reason: 'nothing read yet');
      expect(find.byType(QrImageView), findsNothing);

      await tester.tap(find.text('读取剪贴板'));
      await tester.pumpAndSettle();
      expect(fake.calls.last, 'qr-clipboard');
      expect(find.text('xiaonan'), findsOneWidget);
      expect(find.text('WPA/WPA2 · 隐藏网络'), findsOneWidget);
      expect(find.text('••••••'), findsOneWidget, reason: 'hidden by default');
      expect(find.text('secret'), findsNothing);

      await tester.tap(find.byTooltip('显示密码'));
      await tester.pumpAndSettle();
      expect(find.text('secret'), findsOneWidget);
      await tester.tap(find.byTooltip('复制密码'));
      await tester.pumpAndSettle();
      expect(copied, ['secret']);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();

      await tester.tap(find.text('连接此网络'));
      await tester.pumpAndSettle();
      expect(fake.toolArgs['wifi-join'], {
        'ssid': 'xiaonan',
        'password': 'secret',
        'hidden': true,
      });
      expect(qr.joined, 'xiaonan');
      expect(find.text('已连接，再连一次'), findsOneWidget);
      // The Wi-Fi page was re-read: the connection card knows the network.
      expect(network.connection?.ssid, 'xiaonan');
    });

    testWidgets('a join that fails says why and can be tried again', (
      tester,
    ) async {
      final fake = FakeApi()..qrReadings = [wifiCode('xiaonan', 'wrong')];
      await pumpQr(tester, fake);
      await tester.tap(find.text('读取剪贴板'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('连接此网络'));
      await tester.pumpAndSettle();
      expect(find.text('20 秒内没有连上：请确认密码正确、信号可用'), findsOneWidget);
      expect(find.text('连接此网络'), findsOneWidget);

      fake.joined = wifiConnectionFixture();
      await tester.tap(find.text('连接此网络'));
      await tester.pumpAndSettle();
      expect(find.text('已连接，再连一次'), findsOneWidget);
      expect(find.text('20 秒内没有连上：请确认密码正确、信号可用'), findsNothing);
    });

    testWidgets('without a way to join, a code still hands over its key', (
      tester,
    ) async {
      final fake = FakeApi()..qrReadings = [wifiCode('xiaonan', 'secret')];
      await pumpQr(tester, fake, canJoin: false);
      await tester.tap(find.text('读取剪贴板'));
      await tester.pumpAndSettle();

      expect(find.text('xiaonan'), findsOneWidget);
      expect(find.text('连接此网络'), findsNothing);
      expect(find.text('这台设备上不能一键连接：复制密码后，到系统的 WiFi 设置里连接。'), findsOneWidget);
    });

    testWidgets('a code that names no network is shown as it is', (
      tester,
    ) async {
      final fake = FakeApi()
        ..qrReadings = [
          QrReading(payload: 'https://example.com', wifi: null),
          wifiCode('Guest', ''),
        ];
      await pumpQr(tester, fake);
      await tester.tap(find.text('读取剪贴板'));
      await tester.pumpAndSettle();

      expect(find.text('不是 WiFi 二维码'), findsOneWidget);
      expect(find.text('https://example.com'), findsOneWidget);
      expect(find.text('Guest'), findsOneWidget);
      expect(find.text('WPA/WPA2'), findsOneWidget);
      expect(find.text('开放网络，无需密码'), findsOneWidget);
      expect(find.text('••••••'), findsNothing, reason: 'nothing to hide');
      expect(find.text('连接此网络'), findsOneWidget, reason: 'for Guest');
    });

    testWidgets('a picture without a code says so', (tester) async {
      final fake = FakeApi()..pickedImage = r'C:\pics\blank.png';
      await pumpQr(tester, fake);

      await tester.tap(find.text('选择图片'));
      await tester.pumpAndSettle();
      expect(fake.toolArgs['qr-read'], {'path': r'C:\pics\blank.png'});
      expect(find.text('这张图片里没有二维码'), findsOneWidget);

      fake.qrError = '剪贴板里没有图片';
      await tester.tap(find.text('读取剪贴板'));
      await tester.pumpAndSettle();
      expect(find.text('剪贴板里没有图片'), findsOneWidget);
      expect(find.text('这张图片里没有二维码'), findsNothing);
    });

    testWidgets('a code is made for the network that is typed in', (
      tester,
    ) async {
      final fake = FakeApi();
      await pumpQr(tester, fake);

      await tester.tap(find.text('生成二维码'));
      await tester.pumpAndSettle();
      expect(find.text('网络名不能为空'), findsOneWidget);
      expect(find.byType(QrImageView), findsNothing);

      await tester.enterText(
        find.widgetWithText(TextField, '网络名（SSID）'),
        'demo',
      );
      await tester.enterText(
        find.widgetWithText(TextField, '密码（开放网络留空）'),
        'demo-pass-123',
      );
      await tester.tap(find.text('隐藏网络（不广播网络名）'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('生成二维码'));
      await tester.pumpAndSettle();

      expect(fake.toolArgs['wifi-qr-payload'], {
        'ssid': 'demo',
        'password': 'demo-pass-123',
        'hidden': true,
      });
      expect(find.text('网络名不能为空'), findsNothing);
      expect(find.byType(QrImageView), findsOneWidget);
      expect(
        find.text('WIFI:T:WPA;S:demo;P:demo-pass-123;H:true;;'),
        findsOneWidget,
      );
      expect(find.text('用手机相机扫码即可连接'), findsOneWidget);
    });

    testWidgets('on a short window the code made comes into view', (
      tester,
    ) async {
      const height = 660.0;
      await pumpQr(tester, FakeApi(), size: const Size(1280, height));

      await tester.enterText(
        find.widgetWithText(TextField, '网络名（SSID）'),
        'demo',
      );
      await tester.tap(find.text('生成二维码'));
      await tester.pumpAndSettle();

      final code = tester.getRect(find.byType(QrImageView));
      expect(code.top, greaterThanOrEqualTo(0), reason: 'not under the tabs');
      expect(code.bottom, lessThanOrEqualTo(height));
      expect(
        tester.getRect(find.text('复制二维码内容')).bottom,
        lessThanOrEqualTo(height),
      );
    });
  });
}
