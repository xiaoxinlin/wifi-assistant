import 'package:flutter_test/flutter_test.dart';
import 'package:wifi_assistant/core/devices_controller.dart';
import 'package:wifi_assistant/core/device_view.dart';

import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';

import 'support/fake_api.dart';

void main() {
  setUp(RustLib.dispose);

  Future<(FakeApi, DevicesController)> loaded(FakeApi fake) async {
    RustLib.initMock(api: fake);
    final controller = DevicesController();
    addTearDown(controller.dispose);
    await controller.load();
    return (fake, controller);
  }

  group('DevicesController', () {
    test('lists remembered devices as offline and reads the network', () async {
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
        ..known = [knownDevice('ip:192.168.1.9', ip: '192.168.1.9')];
      final (_, controller) = await loaded(fake);

      expect(controller.primaryInterface?.ipv4, '192.168.1.8');
      expect(controller.visible.map((v) => v.id), ['ip:192.168.1.9']);
      expect(controller.visible.single.online, isFalse);
    });

    test(
      'a sweep shows devices as they arrive and drops the rest when done',
      () async {
        final phone = lanDevice('192.168.1.9', mac: 'AA:00:00:00:00:09');
        final laptop = lanDevice('192.168.1.10', mac: 'AA:00:00:00:00:10');
        final fake = FakeApi()
          ..known = [knownDevice(phone.id, ip: phone.ipv4)]
          ..nextScan = [started(254), found(phone), found(laptop), finished(2)];
        final (_, controller) = await loaded(fake);

        final sweep = controller.scan();
        expect(controller.isScanning, isTrue);
        await sweep;
        await pumpEventQueue();

        expect(controller.isScanning, isFalse);
        expect(controller.error, isNull);
        expect(controller.summary?.found, 2);
        final views = controller.visible;
        // The phone is marked as trusted, so it sorts before the laptop.
        expect(views.map((v) => v.id), [phone.id, laptop.id]);
        expect(views.every((v) => v.online), isTrue);

        // The next sweep sees only the phone: the laptop goes offline. The
        // real store records every device a sweep finds; mirror that.
        fake.known.add(knownDevice(laptop.id, ip: laptop.ipv4));
        fake.nextScan = [started(254), found(phone), finished(1)];
        await controller.scan();
        await pumpEventQueue();
        final after = controller.views;
        expect(after[phone.id]?.online, isTrue);
        expect(after[laptop.id]?.online, isFalse);
        expect(
          after[laptop.id]?.ipv4,
          '192.168.1.10',
          reason: 'last address remembered',
        );
      },
    );

    test('a failed sweep reports why and keeps the previous devices', () async {
      final phone = lanDevice('192.168.1.9', mac: 'AA:00:00:00:00:09');
      final fake = FakeApi()
        ..nextScan = [started(254), found(phone), finished(1)];
      final (_, controller) = await loaded(fake);
      await controller.scan();
      await pumpEventQueue();

      fake.nextScan = [
        started(254),
        found(lanDevice('192.168.1.10', mac: 'AA:00:00:00:00:10')),
        failed('扫描已取消'),
      ];
      await controller.scan();

      expect(controller.isScanning, isFalse);
      expect(controller.error, '扫描已取消');
      expect(controller.views.keys, [phone.id]);
      controller.dismissError();
      expect(controller.error, isNull);
    });

    test('cancel stops the run and tells the core', () async {
      final fake = FakeApi()..nextScan = null;
      final (_, controller) = await loaded(fake);

      final sweep = controller.scan();
      await pumpEventQueue();
      expect(controller.isScanning, isTrue);

      await controller.cancel();
      expect(controller.isScanning, isFalse);
      expect(fake.calls, ['scan', 'cancel']);
      fake.emit(finished(0));
      fake.releaseScan();
      await sweep;
      expect(controller.summary, isNull, reason: 'late events are ignored');
    });

    test('filters count and show the right devices', () async {
      final fake = FakeApi()
        ..known = [
          knownDevice('AA:00:00:00:00:09', ip: '192.168.1.9', known: true),
          knownDevice('ip:192.168.1.50', ip: '192.168.1.50'),
        ]
        ..nextScan = [
          found(
            lanDevice('192.168.1.1', mac: 'BB:00:00:00:00:01', gateway: true),
          ),
          found(lanDevice('192.168.1.8', self: true)),
          found(lanDevice('192.168.1.9', mac: 'AA:00:00:00:00:09')),
          found(
            lanDevice(
              '192.168.1.20',
              mac: 'AA:00:00:00:00:20',
              type: DeviceType.phone,
            ),
          ),
          finished(4),
        ];
      final (_, controller) = await loaded(fake);
      await controller.scan();
      await pumpEventQueue();

      expect(controller.countOf(DeviceFilter.all), 5);
      expect(controller.countOf(DeviceFilter.online), 4);
      expect(controller.countOf(DeviceFilter.offline), 1);
      expect(controller.countOf(DeviceFilter.mine), 1);
      expect(
        controller.countOf(DeviceFilter.stranger),
        1,
        reason: 'gateway and self are not strangers',
      );

      controller.setFilter(DeviceFilter.stranger);
      expect(controller.visible.single.id, 'AA:00:00:00:00:20');
      controller.setFilter(DeviceFilter.offline);
      expect(controller.visible.single.id, 'ip:192.168.1.50');
    });

    test(
      'rows are ordered gateway, this machine, mine, the rest, offline',
      () async {
        final fake = FakeApi()
          ..known = [
            knownDevice('AA:00:00:00:00:02', ip: '192.168.1.2', known: true),
          ]
          ..nextScan = [
            found(lanDevice('192.168.1.10', mac: 'AA:00:00:00:00:10')),
            found(lanDevice('192.168.1.9', mac: 'AA:00:00:00:00:09')),
            found(lanDevice('192.168.1.8', self: true)),
            found(lanDevice('192.168.1.2', mac: 'AA:00:00:00:00:02')),
            found(
              lanDevice('192.168.1.1', mac: 'BB:00:00:00:00:01', gateway: true),
            ),
            finished(5),
          ];
        final (_, controller) = await loaded(fake);
        await controller.scan();
        await pumpEventQueue();

        expect(controller.visible.map((v) => v.ipv4), [
          '192.168.1.1',
          '192.168.1.8',
          '192.168.1.2',
          '192.168.1.9',
          '192.168.1.10',
        ]);
      },
    );

    test(
      'labels are stored and shown at once, and forgetting hides a device',
      () async {
        final phone = lanDevice('192.168.1.9', mac: 'AA:00:00:00:00:09');
        final fake = FakeApi()
          ..known = [knownDevice(phone.id, ip: phone.ipv4)]
          ..nextScan = [started(254), found(phone), finished(1)];
        final (_, controller) = await loaded(fake);

        await controller.setMeta(
          phone.id,
          const DeviceMeta(
            alias: '我的手机',
            icon: '',
            group: '家人',
            known: true,
            note: '',
            muted: false,
          ),
        );
        final view = controller.viewOf(phone.id)!;
        expect(view.name, '我的手机');
        expect(view.isKnown, isTrue);
        expect(fake.known.single.meta.alias, '我的手机');

        await controller.forget(phone.id);
        expect(controller.viewOf(phone.id), isNull);
        expect(fake.known, isEmpty);
      },
    );
  });

  group('adopting a watch sweep', () {
    test('the list shows what the watch found', () async {
      final phone = lanDevice('192.168.1.9', mac: 'AA:00:00:00:00:09');
      final fake = FakeApi()
        ..known = [knownDevice(phone.id, ip: phone.ipv4)]
        ..nextScan = [finished(0)];
      final (_, controller) = await loaded(fake);

      expect(controller.viewOf(phone.id)!.online, isFalse);

      controller.adoptSweep(summaryOf(1), [phone]);

      final view = controller.viewOf(phone.id)!;
      expect(view.online, isTrue);
      expect(view.rttMs, isNull);
      expect(controller.summary?.found, 1);
      expect(controller.finishedAt, isNotNull);
    });

    test('a device the watch no longer sees is offline again', () async {
      final phone = lanDevice('192.168.1.9', mac: 'AA:00:00:00:00:09');
      final fake = FakeApi()
        ..known = [knownDevice(phone.id, ip: phone.ipv4)]
        ..nextScan = [started(254), found(phone), finished(1)];
      final (_, controller) = await loaded(fake);
      await controller.scan();
      expect(controller.visible.single.online, isTrue);

      controller.adoptSweep(summaryOf(0), []);

      expect(controller.visible.single.online, isFalse);
      expect(controller.summary?.found, 0);
    });

    test('a manual scan in progress keeps the stage', () async {
      final fake = FakeApi()
        ..nextScan = null
        ..known = [];
      final (_, controller) = await loaded(fake);

      final scan = controller.scan();
      expect(controller.isScanning, isTrue);
      controller.adoptSweep(summaryOf(5), []);
      expect(controller.isScanning, isTrue);
      expect(controller.summary, isNull);

      await controller.cancel();
      await scan;
    });

    test('the labels of a device the watch met are reloaded', () async {
      final phone = lanDevice('192.168.1.9', mac: 'AA:00:00:00:00:09');
      final fake = FakeApi()..nextScan = [finished(0)];
      final (_, controller) = await loaded(fake);
      expect(controller.viewOf(phone.id), isNull);

      // The sweep taught the store about the device behind the controller's
      // back, the way the core does.
      fake.known = [knownDevice(phone.id, ip: phone.ipv4, alias: '我的手机')];
      controller.adoptSweep(summaryOf(1), [phone]);
      await pumpEventQueue();

      expect(controller.viewOf(phone.id)?.name, '我的手机');
    });
  });

  group('DeviceView', () {
    test('falls back from alias to hostname, vendor, then kind', () {
      DeviceView of(LanDevice d, [KnownDevice? r]) =>
          DeviceView(id: d.id, online: true, device: d, record: r);

      expect(of(lanDevice('192.168.1.5', hostname: 'iphone')).name, 'iphone');
      final labelled = KnownDevice(
        id: 'ip:192.168.1.5',
        meta: const DeviceMeta(
          alias: '爸爸的手机',
          icon: '',
          group: '',
          known: true,
          note: '',
          muted: false,
        ),
        ipv4: '192.168.1.5',
        deviceType: 'phone',
        firstSeenMs: BigInt.zero,
        lastSeenMs: BigInt.zero,
      );
      expect(of(lanDevice('192.168.1.5'), labelled).name, '爸爸的手机');
      expect(of(lanDevice('192.168.1.5', self: true)).name, '本机');
      expect(of(lanDevice('192.168.1.5', type: DeviceType.router)).name, '路由器');
    });

    test('addresses sort numerically and junk sorts last', () {
      expect(ipv4Number('192.168.1.9'), lessThan(ipv4Number('192.168.1.10')));
      expect(ipv4Number('nope'), 1 << 32);
    });
  });
}
