import 'package:material_ui/material_ui.dart';

import '../../core/devices_controller.dart';
import '../../core/device_view.dart';
import '../../core/runtime.dart';
import '../../core/watch_controller.dart';
import '../watch_format.dart';
import '../device_style.dart';
import '../widgets/info_card.dart';
import 'device_detail_page.dart';

/// Devices tab: the network, the watch, and every device on the LAN.
class DevicesPage extends StatelessWidget {
  const DevicesPage({
    super.key,
    required this.runtime,
    required this.devices,
    required this.watch,
  });

  final AppRuntime runtime;
  final DevicesController devices;
  final WatchController watch;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('设备'),
        actions: [
          ListenableBuilder(
            listenable: devices,
            builder: (context, _) => devices.isScanning
                ? IconButton(
                    tooltip: '停止扫描',
                    icon: const Icon(Icons.stop_circle_outlined),
                    onPressed: devices.cancel,
                  )
                : IconButton(
                    tooltip: '重新扫描',
                    icon: const Icon(Icons.refresh),
                    onPressed: devices.scan,
                  ),
          ),
        ],
      ),
      body: ListenableBuilder(
        listenable: runtime,
        builder: (context, _) => switch (runtime.state) {
          BootstrapState.loading => const Center(
            child: CircularProgressIndicator(),
          ),
          BootstrapState.failed => _FailureView(
            message: runtime.error ?? '未知错误',
            onRetry: runtime.start,
          ),
          BootstrapState.ready => _DeviceList(devices, watch),
        },
      ),
    );
  }
}

class _FailureView extends StatelessWidget {
  const _FailureView({required this.message, required this.onRetry});

  final String message;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 560),
        child: Card(
          color: theme.colorScheme.errorContainer,
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('Rust 核心启动失败', style: theme.textTheme.titleMedium),
                const SizedBox(height: 8),
                SelectableText(message),
                const SizedBox(height: 16),
                FilledButton.tonal(onPressed: onRetry, child: const Text('重试')),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _DeviceList extends StatelessWidget {
  const _DeviceList(this.devices, this.watch);

  final DevicesController devices;
  final WatchController watch;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: devices,
      builder: (context, _) {
        final rows = devices.visible;
        final online = rows.where((r) => r.online).toList();
        final offline = rows.where((r) => !r.online).toList();
        final error = devices.error;
        return RefreshIndicator(
          onRefresh: devices.scan,
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 760),
              child: ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 24),
                children: [
                  _NetworkCard(devices),
                  const SizedBox(height: 12),
                  _WatchStrip(watch),
                  const SizedBox(height: 12),
                  _FilterBar(devices),
                  if (error != null) ...[
                    const SizedBox(height: 12),
                    _ErrorLine(message: error, onDismiss: devices.dismissError),
                  ],
                  if (rows.isEmpty)
                    _EmptyHint(
                      scanning: devices.isScanning,
                      filtered: devices.filter != DeviceFilter.all,
                    ),
                  if (online.isNotEmpty) ..._section(context, '在线', online),
                  if (offline.isNotEmpty) ..._section(context, '离线', offline),
                ],
              ),
            ),
          ),
        );
      },
    );
  }

  List<Widget> _section(
    BuildContext context,
    String title,
    List<DeviceView> rows,
  ) {
    final theme = Theme.of(context);
    return [
      Padding(
        padding: const EdgeInsets.fromLTRB(4, 20, 4, 6),
        child: Text(
          '$title · ${rows.length}',
          style: theme.textTheme.titleSmall?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      ),
      Card(
        margin: EdgeInsets.zero,
        clipBehavior: Clip.antiAlias,
        child: Column(
          children: [
            for (final (i, row) in rows.indexed) ...[
              if (i > 0) const Divider(height: 1, indent: 72),
              _DeviceTile(
                view: row,
                onTap: () => Navigator.of(context).push(
                  MaterialPageRoute<void>(
                    builder: (_) => DeviceDetailPage(
                      devices: devices,
                      id: row.id,
                      watch: watch,
                    ),
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    ];
  }
}

/// The addresses of this machine and how the last sweep went.
class _NetworkCard extends StatelessWidget {
  const _NetworkCard(this.devices);

  final DevicesController devices;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final summary = devices.summary;
    final identifying =
        devices.isScanning &&
        devices.total > 0 &&
        devices.done >= devices.total;
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final n in devices.interfaces) ...[
              Row(
                children: [
                  Icon(
                    n.isWifi ? Icons.wifi : Icons.lan,
                    size: 20,
                    color: scheme.primary,
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Text(
                      n.name,
                      style: theme.textTheme.titleSmall,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  const SizedBox(width: 12),
                  Text('${n.ipv4}/${n.prefix}'),
                ],
              ),
              const SizedBox(height: 2),
              Padding(
                padding: const EdgeInsets.only(left: 28),
                child: Text(
                  [
                    if (n.gateway case final gateway?) '网关 $gateway',
                    if (n.mac.isNotEmpty) n.mac,
                  ].join(' · '),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
              const SizedBox(height: 10),
            ],
            if (devices.isScanning) ...[
              ClipRRect(
                borderRadius: BorderRadius.circular(4),
                child: LinearProgressIndicator(
                  value: devices.total > 0
                      ? devices.done / devices.total
                      : null,
                ),
              ),
              const SizedBox(height: 6),
              Text(
                identifying
                    ? '正在识别设备…'
                    : '正在探测 ${devices.done} / ${devices.total} 个地址…',
                style: theme.textTheme.bodySmall,
              ),
            ] else if (summary != null) ...[
              Text(
                '扫描 ${summary.scanned} 个地址，发现 ${summary.found} 台设备'
                ' · 用时 ${(summary.durationMs.toInt() / 100).round() / 10} 秒',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// Whether the watch is on, how it goes, and a button to turn it on or off.
class _WatchStrip extends StatelessWidget {
  const _WatchStrip(this.watch);

  final WatchController watch;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return ListenableBuilder(
      listenable: watch,
      builder: (context, _) {
        final settings = watch.settings;
        final enabled = settings.enabled;
        return Card(
          margin: EdgeInsets.zero,
          child: ListTile(
            dense: true,
            leading: Icon(
              enabled ? Icons.shield : Icons.shield_outlined,
              color: enabled ? scheme.primary : scheme.onSurfaceVariant,
            ),
            title: Text(enabled ? '防蹭网巡检已开启' : '防蹭网巡检未开启'),
            subtitle: Text(
              watch.error ??
                  watchStatus(
                    settings,
                    sweeps: watch.sweeps,
                    online: watch.online,
                    lastSweepAt: watch.lastSweepAt,
                  ),
              style: theme.textTheme.bodySmall?.copyWith(
                color: watch.error != null
                    ? scheme.error
                    : scheme.onSurfaceVariant,
              ),
            ),
            trailing: IconButton(
              tooltip: enabled ? '暂停巡检' : '开启巡检',
              icon: Icon(enabled ? Icons.pause : Icons.play_arrow),
              onPressed: watch.isLoaded
                  ? () => watch.update((s) => s.copyWith(enabled: !enabled))
                  : null,
            ),
          ),
        );
      },
    );
  }
}

class _FilterBar extends StatelessWidget {
  const _FilterBar(this.devices);

  final DevicesController devices;

  @override
  Widget build(BuildContext context) {
    return Wrap(
      spacing: 8,
      children: [
        for (final filter in DeviceFilter.values)
          FilterChip(
            label: Text('${filterLabel(filter)} ${devices.countOf(filter)}'),
            selected: devices.filter == filter,
            onSelected: (_) => devices.setFilter(filter),
          ),
      ],
    );
  }
}

class _ErrorLine extends StatelessWidget {
  const _ErrorLine({required this.message, required this.onDismiss});

  final String message;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      padding: const EdgeInsets.fromLTRB(12, 4, 4, 4),
      decoration: BoxDecoration(
        color: theme.colorScheme.errorContainer,
        borderRadius: BorderRadius.circular(12),
      ),
      child: Row(
        children: [
          Icon(
            Icons.error_outline,
            size: 18,
            color: theme.colorScheme.onErrorContainer,
          ),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              message,
              style: TextStyle(color: theme.colorScheme.onErrorContainer),
            ),
          ),
          IconButton(
            tooltip: '关闭',
            icon: const Icon(Icons.close),
            onPressed: onDismiss,
          ),
        ],
      ),
    );
  }
}

class _EmptyHint extends StatelessWidget {
  const _EmptyHint({required this.scanning, required this.filtered});

  final bool scanning;
  final bool filtered;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final message = scanning
        ? '正在探测局域网，请稍候…'
        : filtered
        ? '没有符合筛选条件的设备'
        : '没有发现其他设备';
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 32),
      child: Column(
        children: [
          Icon(
            Icons.devices_other,
            size: 40,
            color: theme.colorScheme.outlineVariant,
          ),
          const SizedBox(height: 8),
          Text(
            message,
            style: theme.textTheme.bodyMedium?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );
  }
}

class _DeviceTile extends StatelessWidget {
  const _DeviceTile({required this.view, required this.onTap});

  final DeviceView view;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return ListTile(
      leading: CircleAvatar(
        backgroundColor: view.online
            ? scheme.primaryContainer
            : scheme.surfaceContainerHighest,
        foregroundColor: view.online
            ? scheme.onPrimaryContainer
            : scheme.onSurfaceVariant,
        child: Icon(deviceIcon(view.type, view.meta.icon)),
      ),
      title: Row(
        children: [
          Flexible(
            child: Text(
              view.name,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.titleMedium,
            ),
          ),
          const SizedBox(width: 8),
          // Without an alias the row is already called "本机"; the tag would
          // repeat the name.
          if (view.isSelf && view.name != '本机') const Tag('本机'),
          if (view.isGateway) const Tag('网关'),
          if (view.isKnown) const Tag('我的'),
          if (view.isStranger) const Tag('陌生', warning: true),
        ],
      ),
      subtitle: Text(
        deviceSummary(view),
        overflow: TextOverflow.ellipsis,
        style: theme.textTheme.bodySmall?.copyWith(
          color: scheme.onSurfaceVariant,
        ),
      ),
      trailing: view.online && view.rttMs != null
          ? Text(
              '${view.rttMs} ms',
              style: theme.textTheme.bodySmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            )
          : view.online && view.via == 'arp'
          ? Text(
              'ARP',
              style: theme.textTheme.bodySmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            )
          : null,
      onTap: onTap,
    );
  }
}
