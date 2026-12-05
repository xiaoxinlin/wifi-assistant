import 'package:flutter_test/flutter_test.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/ui/device_style.dart' show two;
import 'package:wifi_assistant/ui/watch_format.dart';

import 'support/fake_api.dart';

void main() {
  group('notification text', () {
    test('a device seen for the first time is a new device', () {
      final change = presenceLine(
        'a',
        PresenceKind.online,
        DateTime(2026, 12, 5, 14, 3),
        firstTime: true,
      );

      expect(noticeTitle(change), '发现新设备');
      expect(noticeBody(change), 'iphone（192.168.1.9）首次出现在局域网');
    });

    test('an alias the user gave replaces the learnt name', () {
      final change = presenceLine('a', PresenceKind.online, DateTime(2026));

      expect(noticeTitle(change), '设备上线');
      expect(noticeBody(change, name: '爸爸的手机'), '爸爸的手机（192.168.1.9）上线了');
      expect(noticeBody(change), 'iphone（192.168.1.9）上线了');
    });

    test('leaving is leaving, however it arrived', () {
      final change = presenceLine(
        'a',
        PresenceKind.offline,
        DateTime(2026),
        firstTime: true,
      );

      expect(noticeTitle(change), '设备离线');
      expect(noticeBody(change), 'iphone（192.168.1.9）离线了');
    });
  });

  group('intervals', () {
    test('are said in the largest unit that fits', () {
      expect(intervalLabel(15), '15 秒');
      expect(intervalLabel(60), '1 分钟');
      expect(intervalLabel(300), '5 分钟');
      expect(intervalLabel(3600), '1 小时');
    });

    test('the usual ones are offered, plus one that is set but unusual', () {
      expect(intervalItems(60).map((item) => item.$1), intervalChoices);

      final items = intervalItems(45);
      expect(items.map((item) => item.$1), [
        15,
        30,
        45,
        ...intervalChoices.skip(2),
      ]);
      expect(items[2], (45, '45 秒'));
    });
  });

  group('watchStatus', () {
    final on = WatchSettings(
      enabled: true,
      intervalSecs: BigInt.from(60),
      notifyNew: true,
      notifyState: true,
    );
    final off = WatchSettings(
      enabled: false,
      intervalSecs: BigInt.from(60),
      notifyNew: true,
      notifyState: true,
    );

    test('invites to turn the watch on while it is off', () {
      expect(watchStatus(off, sweeps: 0, online: 0), startsWith('开启后定时扫描'));
    });

    test('waits for the first sweep', () {
      expect(watchStatus(on, sweeps: 0, online: 0), contains('等待第一轮'));
    });

    test('counts the sweeps and says when the last one was', () {
      final status = watchStatus(
        on,
        sweeps: 7,
        online: 5,
        lastSweepAt: DateTime.now(),
      );
      final expected =
          '每 1 分钟 一轮 · 第 7 轮 · 在线 5 台 · 上次 '
          '${two(DateTime.now().hour)}:${two(DateTime.now().minute)}';

      expect(status, expected);
    });
  });

  group('history', () {
    final now = DateTime(2026, 12, 5, 16, 0);
    late List<PresenceEvent> events;

    setUp(() {
      // Newest first, as the core reports them.
      events = [
        presenceLine('a', PresenceKind.offline, DateTime(2026, 12, 5, 15, 40)),
        presenceLine('a', PresenceKind.online, DateTime(2026, 12, 5, 9, 0)),
        presenceLine('a', PresenceKind.online, DateTime(2026, 12, 4, 22, 30)),
        presenceLine(
          'a',
          PresenceKind.online,
          DateTime(2026, 11, 1, 8, 0),
          firstTime: true,
        ),
      ];
    });

    test('lines are grouped under their day, newest day first', () {
      final days = groupByDay(events, now: now);

      expect(days.map((d) => d.$1), ['今天', '昨天', '11-01']);
      expect(days.map((d) => d.$2.length), [2, 1, 1]);
      expect(days.first.$2.first.kind, PresenceKind.offline);
    });

    test('a day of another year carries the year', () {
      final days = groupByDay([
        presenceLine('a', PresenceKind.online, DateTime(2026, 1, 1, 0, 1)),
        presenceLine('a', PresenceKind.online, DateTime(2025, 12, 31, 23, 59)),
      ], now: now);

      expect(days.map((d) => d.$1), ['01-01', '2025-12-31']);
    });

    test('nothing recorded is no days', () {
      expect(groupByDay([], now: now), isEmpty);
    });
  });
}
