import 'package:material_ui/material_ui.dart';

import '../core/device_view.dart';
import '../src/rust/api/model.dart';

/// Icons a user can assign to a device, by the key kept in `DeviceMeta.icon`.
const Map<String, IconData> iconChoices = {
  'phone': Icons.phone_android,
  'tablet': Icons.tablet_android,
  'laptop': Icons.laptop,
  'desktop': Icons.desktop_windows,
  'tv': Icons.tv,
  'router': Icons.router,
  'speaker': Icons.speaker,
  'printer': Icons.print,
  'camera': Icons.videocam,
  'nas': Icons.storage,
  'console': Icons.sports_esports,
  'iot': Icons.lightbulb,
};

/// What the icon choices are called in the picker.
const Map<String, String> iconLabels = {
  'phone': '手机',
  'tablet': '平板',
  'laptop': '笔记本',
  'desktop': '台式机',
  'tv': '电视',
  'router': '路由器',
  'speaker': '音箱',
  'printer': '打印机',
  'camera': '摄像头',
  'nas': '存储',
  'console': '游戏机',
  'iot': '智能设备',
};

/// The user's icon when one is set, else the icon of the inferred kind.
IconData deviceIcon(DeviceType type, String iconKey) =>
    iconChoices[iconKey] ??
    switch (type) {
      DeviceType.router => Icons.router,
      DeviceType.phone => Icons.phone_android,
      DeviceType.computer => Icons.laptop_windows,
      DeviceType.tv => Icons.tv,
      DeviceType.speaker => Icons.speaker,
      DeviceType.printer => Icons.print,
      DeviceType.camera => Icons.videocam,
      DeviceType.nas => Icons.storage,
      DeviceType.console => Icons.sports_esports,
      DeviceType.ioT => Icons.lightbulb,
      DeviceType.unknown => Icons.devices_other,
    };

/// Services usually found behind the ports the fingerprint scan probes.
const Map<int, String> _portServices = {
  21: 'FTP',
  22: 'SSH',
  23: 'Telnet',
  25: 'SMTP',
  53: 'DNS',
  80: 'HTTP',
  110: 'POP3',
  139: 'NetBIOS',
  143: 'IMAP',
  443: 'HTTPS',
  445: 'SMB',
  554: 'RTSP',
  631: 'IPP',
  993: 'IMAPS',
  995: 'POP3S',
  1400: 'Sonos',
  1883: 'MQTT',
  2323: 'Telnet',
  3389: 'RDP',
  5000: 'UPnP',
  5555: 'ADB',
  7000: 'AirPlay',
  7547: 'TR-069',
  8009: 'Cast',
  8080: 'HTTP',
  8443: 'HTTPS',
  8888: 'HTTP',
  9100: '打印',
  49152: 'UPnP',
};

/// A port with the service usually behind it, e.g. "445 SMB".
String portLabel(int port) {
  final service = _portServices[port];
  return service == null ? '$port' : '$port $service';
}

/// How a device's presence was established.
String viaLabel(String via) => switch (via) {
  'icmp' => '回应 Ping',
  'arp' => '回应 ARP',
  'self' => '本机',
  _ => via,
};

String filterLabel(DeviceFilter filter) => switch (filter) {
  DeviceFilter.all => '全部',
  DeviceFilter.online => '在线',
  DeviceFilter.offline => '离线',
  DeviceFilter.mine => '我的',
  DeviceFilter.stranger => '陌生',
};

/// The line under a device name: vendor, host name and address of an online
/// device; the address and the time an offline one was last seen.
String deviceSummary(DeviceView view, {DateTime? now}) {
  if (!view.online) {
    final last = view.lastSeen;
    return last == null
        ? view.ipv4
        : '${view.ipv4} · ${ago(last, now: now)}出现过';
  }
  final host = view.hostname?.trim() ?? '';
  final parts = <String>[
    ?view.vendor,
    if (host.isNotEmpty && host != view.name) host,
    view.ipv4,
  ];
  return parts.join(' · ');
}

/// "刚刚", "5 分钟前", "3 小时前", or the wall-clock time for older moments.
String ago(DateTime time, {DateTime? now}) {
  final current = now ?? DateTime.now();
  final elapsed = current.difference(time);
  if (elapsed.inSeconds < 60) return '刚刚';
  if (elapsed.inMinutes < 60) return '${elapsed.inMinutes} 分钟前';
  if (elapsed.inHours < 24) return '${elapsed.inHours} 小时前';
  return formatTime(time, withYear: time.year != current.year);
}

String formatTime(DateTime time, {bool withYear = false}) =>
    '${withYear ? '${time.year}-' : ''}'
    '${two(time.month)}-${two(time.day)} '
    '${two(time.hour)}:${two(time.minute)}';

String two(int value) => value.toString().padLeft(2, '0');
