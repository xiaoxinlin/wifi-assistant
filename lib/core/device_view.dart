import 'package:flutter/foundation.dart';

import '../src/rust/api/model.dart';
import 'device_types.dart';

/// Chip filters of the device list.
enum DeviceFilter { all, online, offline, mine, stranger }

/// One row of the device list: the newest sweep data merged with what the
/// store remembers about the device.
@immutable
class DeviceView {
  const DeviceView({
    required this.id,
    required this.online,
    this.device,
    this.record,
  });

  static const _noMeta = DeviceMeta(
    alias: '',
    icon: '',
    group: '',
    known: false,
    note: '',
    muted: false,
  );

  /// Stable identity: the MAC address, or `ip:<address>` when it is unknown.
  final String id;

  /// Found by the latest completed sweep, or by the one running now.
  final bool online;

  /// Data of a sweep; `null` for a device only the store remembers.
  final LanDevice? device;

  /// Persisted record (labels, first and last seen); `null` until the store
  /// has learnt about the device.
  final KnownDevice? record;

  DeviceMeta get meta => record?.meta ?? _noMeta;

  DeviceType get type =>
      device?.deviceType ?? deviceTypeFromKey(record?.deviceType ?? '');

  bool get isSelf => device?.isSelf ?? false;

  bool get isGateway => device?.isGateway ?? false;

  /// Marked by the user as trusted.
  bool get isKnown => meta.known;

  /// Its comings and goings do not raise notifications.
  bool get isMuted => meta.muted;

  /// Online, but neither this machine, the gateway, nor marked as trusted.
  bool get isStranger => online && !isKnown && !isSelf && !isGateway;

  String get ipv4 => device?.ipv4 ?? record?.ipv4 ?? '';

  /// The store keeps a record for this device.
  bool get hasRecord => record != null;

  String? get mac => device?.mac ?? record?.mac;

  String? get vendor => device?.vendor ?? record?.vendor;

  String? get hostname => device?.hostname ?? record?.hostname;

  String? get model => device?.model;

  /// How presence was established: "icmp", "arp" or "self"; empty offline.
  String get via => device?.via ?? '';

  int? get rttMs => device?.rttMs;

  bool get macRandomized => device?.macRandomized ?? false;

  List<String> get services => device?.services ?? const [];

  List<int> get openPorts => device?.openPorts ?? const [];

  /// Name for lists: the alias, else the best name discovery came up with.
  String get name {
    final alias = meta.alias.trim();
    if (alias.isNotEmpty) return alias;
    if (isSelf) return '本机';
    for (final candidate in [
      device?.hostname,
      device?.model,
      record?.hostname,
      device?.vendor,
      record?.vendor,
    ]) {
      final name = candidate?.trim() ?? '';
      if (name.isNotEmpty) return name;
    }
    return deviceTypeLabel(type);
  }

  /// When the device was last seen; `null` for a device never found by a sweep.
  DateTime? get lastSeen => _date(device?.seenAtMs ?? record?.lastSeenMs);

  DateTime? get firstSeen => _date(record?.firstSeenMs);

  static DateTime? _date(BigInt? ms) => ms == null || ms == BigInt.zero
      ? null
      : DateTime.fromMillisecondsSinceEpoch(ms.toInt());
}

bool matchesFilter(DeviceView view, DeviceFilter filter) => switch (filter) {
  DeviceFilter.all => true,
  DeviceFilter.online => view.online,
  DeviceFilter.offline => !view.online,
  DeviceFilter.mine => view.isKnown,
  DeviceFilter.stranger => view.isStranger,
};

/// Order of the list: online first, then gateway, this machine, trusted
/// devices, the rest; within a group by address.
int compareDevices(DeviceView a, DeviceView b) {
  if (a.online != b.online) return a.online ? -1 : 1;
  final rank = _rank(a).compareTo(_rank(b));
  if (rank != 0) return rank;
  return ipv4Number(a.ipv4).compareTo(ipv4Number(b.ipv4));
}

int _rank(DeviceView view) => view.isGateway
    ? 0
    : view.isSelf
    ? 1
    : view.isKnown
    ? 2
    : 3;

/// An IPv4 address as a number, so `192.168.1.9` sorts before `192.168.1.10`.
/// Text that is not an address sorts after every address.
int ipv4Number(String ip) {
  final parts = ip.split('.');
  if (parts.length != 4) return 1 << 32;
  var value = 0;
  for (final part in parts) {
    final octet = int.tryParse(part);
    if (octet == null || octet < 0 || octet > 255) return 1 << 32;
    value = (value << 8) | octet;
  }
  return value;
}
