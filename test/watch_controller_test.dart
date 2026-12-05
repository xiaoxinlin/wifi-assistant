import 'package:flutter_test/flutter_test.dart';
import 'package:wifi_assistant/core/watch_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';

import 'support/fake_api.dart';

void main() {
  setUp(RustLib.dispose);

  Future<(FakeApi, WatchController)> loaded(FakeApi fake) async {
    RustLib.initMock(api: fake);
    final controller = WatchController();
    addTearDown(controller.dispose);
    await controller.load();
    return (fake, controller);
  }

  PresenceEvent presence(
    String id,
    PresenceKind kind, {
    bool firstTime = false,
  }) => PresenceEvent(
    id: id,
    name: id,
    ipv4: '192.168.1.9',
    kind: kind,
    firstTime: firstTime,
    atMs: BigInt.from(1000),
  );

  WatchEvent sweep(
    int count, {
    int online = 3,
    PresenceEvent? change,
    bool notify = false,
  }) => watchEventOf(count, online: online, change: change, notify: notify);

  group('WatchController', () {
    test('reads the settings and stays off when it was left off', () async {
      final (fake, controller) = await loaded(FakeApi());

      expect(controller.isLoaded, isTrue);
      expect(controller.isRunning, isFalse);
      expect(controller.settings.enabled, isFalse);
      expect(fake.calls, ['watch-settings']);
    });

    test('starts by itself when it was left on', () async {
      final fake = FakeApi()
        ..watchSettingsValue = WatchSettings(
          enabled: true,
          intervalSecs: BigInt.from(30),
          notifyNew: true,
          notifyState: false,
        );
      final (_, controller) = await loaded(fake);

      expect(controller.isRunning, isTrue);
      expect(fake.calls, ['watch-settings', 'watch-start']);
    });

    test('turning on stores the settings, then starts the loop', () async {
      final (fake, controller) = await loaded(FakeApi());

      await controller.update(
        (s) => s.copyWith(enabled: true, intervalSecs: 120),
      );

      expect(fake.watchSettingsValue.enabled, isTrue);
      expect(fake.watchSettingsValue.intervalSecs, BigInt.from(120));
      expect(controller.isRunning, isTrue);
      expect(fake.calls, [
        'watch-settings',
        'watch-set-settings',
        'watch-start',
      ]);
    });

    test(
      'turning off stops the loop; turning on again starts a new one',
      () async {
        final (fake, controller) = await loaded(FakeApi());
        await controller.update((s) => s.copyWith(enabled: true));
        await controller.update((s) => s.copyWith(enabled: false));

        expect(controller.isRunning, isFalse);
        expect(fake.watchSettingsValue.enabled, isFalse);
        expect(fake.calls, [
          'watch-settings',
          'watch-set-settings',
          'watch-start',
          'watch-set-settings',
          'watch-stop',
        ]);

        await controller.update((s) => s.copyWith(enabled: true));
        expect(controller.isRunning, isTrue);
        expect(fake.calls.where((c) => c == 'watch-start'), hasLength(2));
      },
    );

    test('a change that is not a change is left alone', () async {
      final (fake, controller) = await loaded(FakeApi());

      await controller.update((s) => s.copyWith(intervalSecs: 60));

      expect(fake.calls, ['watch-settings']);
    });

    test('follows the sweeps and forwards what is worth telling', () async {
      final (fake, controller) = await loaded(FakeApi());
      fake.toolScripts['watch-start'] = [
        sweep(1, online: 4),
        sweep(
          2,
          online: 5,
          change: presence('a', PresenceKind.online, firstTime: true),
          notify: true,
        ),
        sweep(3, online: 4, change: presence('a', PresenceKind.offline)),
      ];
      final notices = <PresenceEvent>[];
      controller.notices.listen(notices.add);

      await controller.update((s) => s.copyWith(enabled: true));
      await pumpEventQueue();

      expect(controller.sweeps, 3);
      expect(controller.online, 4);
      expect(controller.lastSweepAt, isNotNull);
      expect(notices.map((n) => (n.id, n.kind)), [('a', PresenceKind.online)]);
      // The core ended the stream: the watch is over, the setting stays.
      expect(controller.isRunning, isFalse);
      expect(controller.settings.enabled, isTrue);
      expect(controller.error, isNull);
    });

    test('a failure from the core stops the watch and is shown', () async {
      final (fake, controller) = await loaded(FakeApi());
      fake.toolErrors['watch-start'] = '核心尚未初始化';

      await controller.update((s) => s.copyWith(enabled: true));
      await pumpEventQueue();

      expect(controller.isRunning, isFalse);
      expect(controller.error, '核心尚未初始化');
    });

    test('a restart clears the error and the counts', () async {
      final (fake, controller) = await loaded(FakeApi());
      fake.toolErrors['watch-start'] = '核心尚未初始化';
      await controller.update((s) => s.copyWith(enabled: true));
      await pumpEventQueue();
      expect(controller.error, isNotNull);

      await controller.start();

      expect(controller.error, isNull);
      expect(controller.isRunning, isTrue);
      expect(controller.sweeps, 0);
    });

    test('settings the core refuses are put back', () async {
      final (fake, controller) = await loaded(FakeApi());
      fake.watchSaveError = '磁盘已满';

      await controller.update((s) => s.copyWith(enabled: true));

      expect(controller.settings.enabled, isFalse);
      expect(controller.error, '磁盘已满');
      expect(controller.isRunning, isFalse);
      expect(fake.calls, ['watch-settings', 'watch-set-settings']);
    });

    test(
      'changing the interval of a running watch does not restart it',
      () async {
        final (fake, controller) = await loaded(FakeApi());
        await controller.update((s) => s.copyWith(enabled: true));

        await controller.update(
          (s) => s.copyWith(intervalSecs: 300, notifyNew: false),
        );

        expect(controller.isRunning, isTrue);
        expect(fake.calls, [
          'watch-settings',
          'watch-set-settings',
          'watch-start',
          'watch-set-settings',
        ]);
        expect(fake.watchSettingsValue.intervalSecs, BigInt.from(300));
        expect(fake.watchSettingsValue.notifyNew, isFalse);
      },
    );
  });

  group('WatchSettingsCopy', () {
    test('leaves what is not given alone', () {
      final base = WatchSettings(
        enabled: true,
        intervalSecs: BigInt.from(45),
        notifyNew: false,
        notifyState: true,
      );

      final changed = base.copyWith(enabled: false, notifyState: false);

      expect(changed.enabled, isFalse);
      expect(changed.intervalSecs, BigInt.from(45));
      expect(changed.notifyNew, isFalse);
      expect(changed.notifyState, isFalse);
    });
  });
}
