import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:wifi_assistant/core/host_controller.dart';
import 'package:wifi_assistant/core/network_controller.dart';
import 'package:wifi_assistant/core/qr_controller.dart';
import 'package:wifi_assistant/core/runtime.dart';
import 'package:wifi_assistant/core/transfer_controller.dart';
import 'package:wifi_assistant/core/watch_controller.dart';
import 'package:wifi_assistant/platform/android_format.dart';
import 'package:wifi_assistant/platform/host_bridge.dart';
import 'package:wifi_assistant/platform/wifi_source.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';

import 'support/fake_api.dart';
import 'support/fake_bridge.dart';

/// The Android side of the app: what the Kotlin layer reports, read into
/// the models the Windows pages already use, and what the host is asked for.
void main() {
  setUp(RustLib.dispose);

  /// The core's arithmetic, on a stand-in that knows the same rules.
  FakeApi core() {
    final fake = FakeApi();
    RustLib.initMock(api: fake);
    return fake;
  }

  /// A bridge whose streams end with the test.
  FakeBridge bridgeOf() {
    final bridge = FakeBridge();
    addTearDown(bridge.close);
    return bridge;
  }

  group('what the Kotlin layer reports', () {
    test(
      'a link reads as the connection, with what the core works out',
      () async {
        final fake = core();
        final connection = await connectionFrom({
          'ssid': 'xiaonan',
          'bssid': '74:05:a5:d7:91:ec',
          'rssi': -45,
          'frequencyMhz': 5180,
          'standard': 4,
          'auth': 'WPA2-Personal',
          'cipher': 'AES',
          'rxMbps': 300,
          'txMbps': 240,
        });

        expect(connection.interfaceName, 'Wi-Fi');
        expect(connection.ssid, 'xiaonan');
        expect(connection.bssid, '74:05:a5:d7:91:ec');
        expect(
          connection.signal,
          100,
          reason: 'twice the strength over -100, capped',
        );
        expect(connection.channel, 36);
        expect(connection.frequencyKhz, 5180000);
        expect(connection.band, '5G');
        expect(connection.phy, 'ac');
        expect(connection.rxRateKbps, 300000);
        expect(connection.txRateKbps, 240000);
        expect(connection.auth, 'WPA2-Personal');
        expect(connection.cipher, 'AES');
        expect(connection.profile, isEmpty);
        expect(
          fake.calls,
          containsAll([
            'wifi-channel-from-khz',
            'wifi-band-from-khz',
            'wifi-quality-from-rssi',
          ]),
        );
      },
    );

    test('a network of the scan is placed on its channel and marked', () async {
      core();
      final network = await networkFrom(
        {
          'ssid': 'xiaonan',
          'bssid': 'aa:00:00:00:00:01',
          'rssi': -60,
          'frequencyMhz': 2437,
          'standard': 2,
          'auth': 'WPA3-Personal',
          'cipher': 'AES',
        },
        saved: {'xiaonan'},
      );
      expect(network.channel, 6);
      expect(network.band, '2.4G');
      expect(network.phy, 'n');
      expect(network.signal, 80);
      expect(network.secured, isTrue);
      expect(network.hasProfile, isTrue);

      final open = await networkFrom({
        'ssid': 'guest',
        'rssi': -90,
        'frequencyMhz': 5955,
        'auth': '开放',
        'cipher': '无',
      }, saved: {});
      expect(open.band, '6G');
      expect(open.channel, 1);
      expect(open.signal, 20);
      expect(open.secured, isFalse);
      expect(open.hasProfile, isFalse);
      expect(open.phy, isEmpty, reason: 'the scan did not say');
    });

    test('a reading is a sample, or nothing when off the network', () async {
      core();
      final off = await sampleFrom({'atMs': 5000});
      expect(off.connected, isFalse);
      expect(off.atMs, BigInt.from(5000));
      expect(off.rxRateKbps, 0);

      final on = await sampleFrom({
        'atMs': 6000,
        'connected': true,
        'rssi': -50,
        'rxMbps': 100,
        'txMbps': 50,
      });
      expect(on.connected, isTrue);
      expect(on.signal, 100);
      expect(on.rssi, -50);
      expect(on.rxRateKbps, 100000);
      expect(on.txRateKbps, 50000);
    });

    test('a remembered network has no key to show', () {
      final profile = profileFrom({
        'ssid': 'xiaonan',
        'auth': 'WPA2-Personal',
        'open': false,
        'hidden': true,
      });
      expect(profile.ssid, 'xiaonan');
      expect(profile.auth, 'WPA2-Personal');
      expect(profile.open, isFalse);
      expect(profile.hidden, isTrue);
      expect(profile.key, isNull);
      expect(profile.qrPayload, isNull);
    });

    test('a generation is named the way the pages name it', () {
      expect(phyOf(1, 2412), 'b');
      expect(phyOf(1, 5180), 'a');
      expect(phyOf(2, 2412), 'n');
      expect(phyOf(4, 5180), 'ac');
      expect(phyOf(5, 5180), 'ax');
      expect(phyOf(6, 5180), 'ad');
      expect(phyOf(7, 5180), 'be');
      expect(phyOf(0, 5180), isEmpty);
      expect(phyOf(99, 5180), isEmpty);
    });

    test('what is missing or oddly typed reads as nothing', () {
      const raw = {'a': 'text', 'b': 7, 'c': 2.6, 'd': null, 'e': true};
      expect(textOf(raw, 'a'), 'text');
      expect(textOf(raw, 'b'), '7');
      expect(textOf(raw, 'd'), isEmpty);
      expect(textOf(raw, 'missing'), isEmpty);
      expect(intOf(raw, 'b'), 7);
      expect(intOf(raw, 'c'), 3);
      expect(intOf(raw, 'a'), 0);
      expect(intOf(raw, 'd'), 0);
      expect(boolOf(raw, 'e'), isTrue);
      expect(boolOf(raw, 'a'), isFalse);
      expect(boolOf(raw, 'd'), isFalse);
    });
  });

  group('AndroidWifiSource', () {
    test('no network is said with a code of its own', () async {
      core();
      final bridge = bridgeOf();
      final source = AndroidWifiSource(bridge);

      await expectLater(
        source.connection(),
        throwsA(
          isA<WifiUnavailable>()
              .having((e) => e.code, 'code', WifiUnavailable.none)
              .having((e) => e.fixable, 'fixable', isFalse),
        ),
      );

      bridge.link = {'ssid': 'xiaonan', 'rssi': -50, 'frequencyMhz': 5180};
      expect((await source.connection()).ssid, 'xiaonan');
    });

    test(
      'a refusal keeps its code, so the page can offer the way out',
      () async {
        core();
        final bridge = bridgeOf()
          ..failures['connection'] = PlatformException(
            code: WifiUnavailable.permission,
            message: '需要定位权限',
          );
        final source = AndroidWifiSource(bridge);

        await expectLater(
          source.connection(),
          throwsA(
            isA<WifiUnavailable>()
                .having((e) => e.code, 'code', WifiUnavailable.permission)
                .having((e) => e.message, 'message', '需要定位权限')
                .having((e) => e.fixable, 'fixable', isTrue),
          ),
        );
      },
    );

    test(
      'a scan is strongest first, planned by the core, and noted when stale',
      () async {
        final fake = core();
        final bridge = bridgeOf()
          ..around = (
            networks: [
              {
                'ssid': 'far',
                'bssid': '02:00:00:00:00:02',
                'rssi': -80,
                'frequencyMhz': 2412,
                'auth': '开放',
              },
              {
                'ssid': 'near',
                'bssid': '02:00:00:00:00:01',
                'rssi': -50,
                'frequencyMhz': 2437,
                'auth': 'WPA2-Personal',
                'cipher': 'AES',
              },
            ],
            fresh: false,
          )
          ..remembered = [
            {'ssid': 'near', 'auth': 'WPA2-Personal', 'open': false},
          ];
        final source = AndroidWifiSource(bridge);

        final scan = await source.scan();
        expect(scan.result.networks.map((n) => n.ssid), ['near', 'far']);
        expect(scan.result.networks.first.hasProfile, isTrue);
        expect(scan.result.networks.last.hasProfile, isFalse);
        expect(scan.result.networks.first.channel, 6);
        expect(fake.calls, contains('wifi-channel-plans'));
        expect(scan.note, contains('系统限制了扫描次数'));

        bridge.around = (networks: const [], fresh: true);
        expect((await source.scan()).note, isNull);
      },
    );

    test(
      'the remembered networks come with a note on what was left out',
      () async {
        core();
        final bridge = bridgeOf();
        final source = AndroidWifiSource(bridge);

        final empty = await source.savedProfiles();
        expect(empty.profiles, isEmpty);
        expect(empty.note, contains('不向应用开放已保存的网络列表'));

        bridge.remembered = [
          {'ssid': 'xiaonan', 'auth': 'WPA2-Personal', 'open': false},
        ];
        final kept = await source.savedProfiles();
        expect(kept.profiles.single.ssid, 'xiaonan');
        expect(kept.note, contains('不向应用提供已保存网络的密码'));
      },
    );

    test('a join is asked of the system, and its answer passed on', () async {
      core();
      final bridge = bridgeOf();
      final source = AndroidWifiSource(bridge);

      await source.join(ssid: 'xiaonan', password: 'secret', hidden: true);
      expect(bridge.joined, (
        ssid: 'xiaonan',
        password: 'secret',
        hidden: true,
      ));

      bridge.failures['join'] = PlatformException(
        code: 'suggested',
        message: '已交给系统',
      );
      await expectLater(
        source.join(ssid: 'xiaonan', password: 'secret', hidden: false),
        throwsA(
          isA<WifiUnavailable>()
              .having((e) => e.code, 'code', 'suggested')
              .having((e) => e.fixable, 'fixable', isFalse),
        ),
      );
    });

    test('readings come through as samples', () async {
      core();
      final bridge = bridgeOf();
      final seen = <SignalSample>[];
      final listening = AndroidWifiSource(bridge).signal().listen(seen.add);
      bridge.readings
        ..add({'atMs': 1000})
        ..add({
          'atMs': 2000,
          'connected': true,
          'rssi': -50,
          'rxMbps': 10,
          'txMbps': 5,
        });
      await pumpEventQueue();
      await listening.cancel();
      expect(seen.map((s) => s.connected), [false, true]);
      expect(seen.last.rxRateKbps, 10000);
    });

    test('the source follows the platform', () {
      expect(defaultWifiSource(FakeBridge()), isA<AndroidWifiSource>());
      expect(
        defaultWifiSource(FakeBridge(android: false)),
        isA<RustWifiSource>(),
      );
    });
  });

  group('NetworkController on Android', () {
    test('what keeps the connection from being told is kept apart', () async {
      core();
      final bridge = bridgeOf()
        ..failures['connection'] = PlatformException(
          code: WifiUnavailable.locationOff,
          message: '定位服务没有打开',
        );
      final network = NetworkController(source: AndroidWifiSource(bridge));
      addTearDown(network.dispose);

      await network.load();
      expect(network.connection, isNull);
      expect(network.connectionError, '定位服务没有打开');
      expect(network.connectionProblem?.code, WifiUnavailable.locationOff);

      // The user turns it on and comes back.
      bridge.link = {'ssid': 'xiaonan', 'rssi': -50, 'frequencyMhz': 5180};
      await network.networkChanged();
      expect(network.connection?.ssid, 'xiaonan');
      expect(network.connectionProblem, isNull);
    });

    test('a scan the system did not run is shown with its remark', () async {
      core();
      final bridge = bridgeOf()
        ..link = {'ssid': 'xiaonan', 'rssi': -50, 'frequencyMhz': 5180}
        ..around = (
          networks: [
            {
              'ssid': 'near',
              'bssid': '02:00:00:00:00:01',
              'rssi': -50,
              'frequencyMhz': 2437,
              'auth': 'WPA2-Personal',
              'cipher': 'AES',
            },
          ],
          fresh: false,
        );
      final network = NetworkController(source: AndroidWifiSource(bridge));
      addTearDown(network.dispose);

      await network.load();
      await network.scan();
      expect(network.scanResult?.networks.single.ssid, 'near');
      expect(network.scanNote, contains('系统限制了扫描次数'));
      expect(network.profilesNote, contains('不向应用开放已保存的网络列表'));
    });

    test('a refused scan is said with its code', () async {
      core();
      final bridge = bridgeOf()
        ..failures['scan'] = PlatformException(
          code: WifiUnavailable.permission,
          message: '需要定位权限',
        );
      final network = NetworkController(source: AndroidWifiSource(bridge));
      addTearDown(network.dispose);

      await network.scan();
      expect(network.scanError, '需要定位权限');
      expect(network.scanProblem?.fixable, isTrue);
    });
  });

  group('QrController on Android', () {
    test('the picture is picked by the platform layer', () async {
      core();
      final bridge = bridgeOf();
      final qr = QrController(
        source: AndroidWifiSource(bridge),
        choosePicture: bridge.pickImage,
      );
      addTearDown(qr.dispose);

      // The user backs out of the picker.
      await qr.readPicture();
      expect(bridge.calls, ['pickImage']);
      expect(qr.readings, isEmpty);
      expect(qr.readError, isNull);
      expect(qr.isReading, isFalse);
    });
  });

  group('HostController', () {
    test(
      'the platform keeps the app alive, once however many reasons',
      () async {
        final bridge = bridgeOf();
        final host = HostController(bridge: bridge);
        addTearDown(host.dispose);

        await host.keepRunning('watch');
        await host.keepRunning('share');
        await host.keepRunning('watch');
        expect(bridge.keeping, ['startWatch']);

        await host.doneKeeping('watch');
        expect(bridge.keeping, [
          'startWatch',
        ], reason: 'the share still needs it');
        await host.doneKeeping('share');
        expect(bridge.keeping, ['startWatch', 'stopWatch']);
      },
    );

    test('on Android a notice is a system notification', () async {
      final bridge = bridgeOf();
      final host = HostController(bridge: bridge);
      addTearDown(host.dispose);

      await host.notify(title: '设备上线', body: 'iphone 上线了');
      expect(bridge.notes, [(title: '设备上线', body: 'iphone 上线了')]);
      expect(host.error, isNull);
    });

    test('the back button leaves the screen without ending the app', () async {
      final bridge = bridgeOf();
      final host = HostController(bridge: bridge);
      addTearDown(host.dispose);

      await host.moveToBackground();
      expect(bridge.calls, contains('moveToBackground'));
    });

    test('a host that fails to answer says so instead of throwing', () async {
      final bridge = bridgeOf()
        ..failures['startWatch'] = PlatformException(
          code: 'gone',
          message: 'no activity',
        );
      final host = HostController(bridge: bridge);
      addTearDown(host.dispose);

      await host.keepRunning('watch');
      expect(host.error, 'no activity');
    });

    test('without the platform layer nothing is asked for', () async {
      final host = HostController();
      addTearDown(host.dispose);

      expect(host.isAndroid, isFalse);
      await host.keepRunning('watch');
      await host.notify(title: 'a', body: 'b');
      expect(host.error, isNull);
      expect(await host.permissions(), Permissions.granted);
    });

    test('permission states are named and their ways told apart', () {
      expect(Permissions.label(PermissionState.granted), '已允许');
      expect(Permissions.label(PermissionState.notAsked), '未询问');
      expect(Permissions.label(PermissionState.denied), '已拒绝');
      expect(Permissions.label(PermissionState.neverAsk), '已禁止');
      expect(Permissions.canAsk(PermissionState.notAsked), isTrue);
      expect(Permissions.canAsk(PermissionState.denied), isTrue);
      expect(Permissions.canAsk(PermissionState.neverAsk), isFalse);
      expect(Permissions.canAsk(PermissionState.granted), isFalse);
    });
  });

  group('WatchController', () {
    test(
      'the host is told when the watch comes up and when it goes down',
      () async {
        RustLib.initMock(api: FakeApi());
        final told = <String>[];
        final watch = WatchController(
          onStarted: () async => told.add('up'),
          onStopped: () async => told.add('down'),
        );
        addTearDown(watch.dispose);

        await watch.start();
        expect(told, ['up']);
        await watch.stop();
        expect(told, ['up', 'down']);
      },
    );

    test('the core ending the stream lets the host go too', () async {
      RustLib.initMock(
        api: FakeApi()
          ..toolScripts['watch-start'] = [watchEventOf(1, online: 0)],
      );
      final told = <String>[];
      final watch = WatchController(
        onStarted: () async => told.add('up'),
        onStopped: () async => told.add('down'),
      );
      addTearDown(watch.dispose);

      await watch.start();
      await pumpEventQueue();
      expect(watch.isRunning, isFalse, reason: 'the stream is over');
      expect(told, ['up', 'down']);
    });
  });

  group('AppRuntime', () {
    test(
      'the core is told the DNS servers, now and after a network change',
      () async {
        final fake = FakeApi();
        RustLib.initMock(api: fake);
        final bridge = bridgeOf()..servers = ['192.168.1.1', 'fe80::1%wlan0'];
        final runtime = AppRuntime(
          dataDirProvider: () async => Directory.systemTemp,
          bridge: bridge,
        );
        addTearDown(runtime.dispose);

        await runtime.start();
        expect(fake.dnsServers, ['192.168.1.1', 'fe80::1%wlan0']);

        bridge.servers = ['192.168.2.1'];
        await runtime.networkChanged();
        expect(fake.dnsServers, ['192.168.2.1']);
        expect(fake.calls.where((c) => c == 'core-set-dns').length, 2);
        expect(runtime.bridge, bridge);
      },
    );

    test('without servers to tell the core is not bothered', () async {
      final fake = FakeApi();
      RustLib.initMock(api: fake);
      final runtime = AppRuntime(
        dataDirProvider: () async => Directory.systemTemp,
      );
      addTearDown(runtime.dispose);

      await runtime.start();
      expect(fake.calls, isNot(contains('core-set-dns')));
    });
  });

  group('TransferController on Android', () {
    final arrived = TransferEvent(
      direction: TransferDirection.receive,
      kind: TransferKind.done,
      name: 'cat.jpg',
      bytes: BigInt.from(2048),
      total: BigInt.from(2048),
    );

    test(
      'a received file is handed to the platform, and the record says where',
      () async {
        final fake = FakeApi();
        RustLib.initMock(api: fake);
        final bridge = bridgeOf();
        final share = TransferController.forPlatform(bridge);
        addTearDown(share.dispose);

        expect(share.canChooseReceiveDir, isFalse, reason: 'no folder dialog');
        expect(share.canRevealReceiveDir, isFalse);
        expect(share.savesToDownloads, isTrue);

        await share.load();
        fake.emitTool('transfer-events', arrived);
        await pumpEventQueue();
        expect(bridge.calls, contains('publishDownload'));
        expect(share.savedTo('cat.jpg'), '下载/cat.jpg');

        // A file sent is nobody's to move.
        fake.emitTool(
          'transfer-events',
          TransferEvent(
            direction: TransferDirection.send,
            kind: TransferKind.done,
            name: 'cat.jpg',
            bytes: BigInt.from(2048),
            total: BigInt.from(2048),
          ),
        );
        await pumpEventQueue();
        expect(
          bridge.calls.where((c) => c == 'publishDownload').length,
          1,
          reason: 'only what came in is put into Downloads',
        );
      },
    );

    test(
      'a host that cannot take the file leaves it in the receive folder',
      () async {
        final fake = FakeApi();
        RustLib.initMock(api: fake);
        final bridge = bridgeOf()
          ..failures['publishDownload'] = PlatformException(
            code: 'no',
            message: 'no',
          );
        final share = TransferController.forPlatform(bridge);
        addTearDown(share.dispose);

        await share.load();
        fake.emitTool('transfer-events', arrived);
        await pumpEventQueue();
        expect(share.savedTo('cat.jpg'), isNull);
        expect(share.error, isNull, reason: 'the page still names the folder');
      },
    );

    test(
      'picked files come from the platform, and the reading is seen',
      () async {
        final fake = FakeApi();
        RustLib.initMock(api: fake);
        final bridge = bridgeOf()..files = ['/cache/picked/1-cat.jpg'];
        final share = TransferController.forPlatform(bridge);
        addTearDown(share.dispose);
        await share.load();

        final gate = Completer<void>();
        bridge.pickGate = gate;
        final picking = share.addFiles();
        await pumpEventQueue();
        expect(share.isPicking, isTrue);

        gate.complete();
        await picking;
        expect(share.isPicking, isFalse);
        expect(bridge.calls, contains('pickFiles'));
        expect(share.files.single.name, '1-cat.jpg');
      },
    );
  });
}
