import '../src/rust/api/model.dart';
import 'device_style.dart';

/// The intervals the settings offer, in seconds.
const intervalChoices = [15, 30, 60, 120, 300, 600, 1800, 3600];

/// "15 秒", "1 分钟", "1 小时".
String intervalLabel(int seconds) => seconds % 3600 == 0
    ? '${seconds ~/ 3600} 小时'
    : seconds % 60 == 0
    ? '${seconds ~/ 60} 分钟'
    : '$seconds 秒';

/// The choices for the interval field: the usual ones, plus whatever is set
/// if it is not among them.
List<(int, String)> intervalItems(int current) {
  final seconds = {...intervalChoices, current}.where((s) => s > 0).toList()
    ..sort();
  return [for (final s in seconds) (s, intervalLabel(s))];
}

/// The headline of a notification: what kind of thing happened.
String noticeTitle(PresenceEvent change) => switch (change.kind) {
  PresenceKind.online when change.firstTime => '发现新设备',
  PresenceKind.online => '设备上线',
  PresenceKind.offline => '设备离线',
};

/// What a notification says: who, where, and what they did. [name] replaces
/// what was learnt at the time, for a device the user has renamed.
String noticeBody(PresenceEvent change, {String? name}) {
  final who = '${name ?? change.name}（${change.ipv4}）';
  return switch (change.kind) {
    PresenceKind.online when change.firstTime => '$who首次出现在局域网',
    PresenceKind.online => '$who上线了',
    PresenceKind.offline => '$who离线了',
  };
}

/// What one line of the history says happened.
String presenceLabel(PresenceKind kind) => switch (kind) {
  PresenceKind.online => '上线',
  PresenceKind.offline => '离线',
};

/// Where the watch stands, for the settings and the devices page.
String watchStatus(
  WatchSettings settings, {
  required int sweeps,
  required int online,
  DateTime? lastSweepAt,
  DateTime? now,
}) {
  if (!settings.enabled) return '开启后定时扫描局域网，新设备和上下线会提醒你';
  if (sweeps == 0 || lastSweepAt == null) {
    return '每 ${intervalLabel(settings.intervalSecs.toInt())} 一轮 · 等待第一轮…';
  }
  final today = DateTime.now();
  final sameDay =
      lastSweepAt.year == today.year &&
      lastSweepAt.month == today.month &&
      lastSweepAt.day == today.day;
  return '每 ${intervalLabel(settings.intervalSecs.toInt())} 一轮 · 第 $sweeps 轮 · 在线 $online 台'
      ' · 上次 ${sameDay ? '${two(lastSweepAt.hour)}:${two(lastSweepAt.minute)}' : formatTime(lastSweepAt)}';
}

/// "今天", "昨天", or the date, for a heading above the lines of one day.
String dayLabel(DateTime day, {required DateTime now}) {
  final today = DateTime(now.year, now.month, now.day);
  final that = DateTime(day.year, day.month, day.day);
  final days = today.difference(that).inDays;
  if (days == 0) return '今天';
  if (days == 1) return '昨天';
  return '${day.year != now.year ? '${day.year}-' : ''}${two(day.month)}-${two(day.day)}';
}

/// The lines of the history grouped by day, newest day first; within a day
/// the order is kept.
///
/// Events come newest first, as the core reports them.
List<(String, List<PresenceEvent>)> groupByDay(
  List<PresenceEvent> events, {
  required DateTime now,
}) {
  DateTime dateOf(PresenceEvent event) {
    final time = DateTime.fromMillisecondsSinceEpoch(event.atMs.toInt());
    return DateTime(time.year, time.month, time.day);
  }

  final groups = <(DateTime, List<PresenceEvent>)>[];
  for (final event in events) {
    final date = dateOf(event);
    if (groups.isEmpty || groups.last.$1 != date) {
      groups.add((date, [event]));
    } else {
      groups.last.$2.add(event);
    }
  }
  return [
    for (final (date, lines) in groups) (dayLabel(date, now: now), lines),
  ];
}
