import '../src/rust/api/model.dart';

/// Stable key of a device kind, spelled the way the Rust store persists it.
String deviceTypeKey(DeviceType type) => switch (type) {
  DeviceType.unknown => 'unknown',
  DeviceType.router => 'router',
  DeviceType.phone => 'phone',
  DeviceType.computer => 'computer',
  DeviceType.tv => 'tv',
  DeviceType.speaker => 'speaker',
  DeviceType.printer => 'printer',
  DeviceType.camera => 'camera',
  DeviceType.nas => 'nas',
  DeviceType.console => 'console',
  DeviceType.ioT => 'iot',
};

/// Chinese label of a device kind.
String deviceTypeLabel(DeviceType type) => switch (type) {
  DeviceType.unknown => '未知设备',
  DeviceType.router => '路由器',
  DeviceType.phone => '手机 / 平板',
  DeviceType.computer => '电脑',
  DeviceType.tv => '电视 / 投屏设备',
  DeviceType.speaker => '音箱',
  DeviceType.printer => '打印机',
  DeviceType.camera => '摄像头',
  DeviceType.nas => 'NAS',
  DeviceType.console => '游戏主机',
  DeviceType.ioT => '智能设备',
};

/// The kind stored under `key`; anything unrecognised, including the empty key
/// of a device that was never classified, reads as [DeviceType.unknown].
DeviceType deviceTypeFromKey(String key) =>
    DeviceType.values.where((t) => deviceTypeKey(t) == key).firstOrNull ??
    DeviceType.unknown;
