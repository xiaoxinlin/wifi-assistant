import 'package:material_ui/material_ui.dart';

import '../../../core/host_controller.dart';
import '../../../core/network_controller.dart';
import '../../../src/rust/api/model.dart';
import '../../charts/channel_chart.dart';
import 'wifi_guide.dart';
import '../../widgets/info_card.dart';
import '../../wifi_format.dart';

/// The access points around, and how busy their channels are.
class ChannelsTab extends StatelessWidget {
  const ChannelsTab({super.key, required this.network, required this.host});

  final NetworkController network;

  /// Clears what kept the last scan from running.
  final HostController host;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return ListenableBuilder(
      listenable: network,
      builder: (context, _) {
        final scan = network.scanResult;
        final error = network.scanError;
        final scanning = network.isScanning;
        final current = network.connection;
        return ListView(
          primary: false,
          padding: const EdgeInsets.all(16),
          children: [
            Align(
              alignment: Alignment.topCenter,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 760),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Row(
                      children: [
                        Expanded(
                          child: Text(
                            '周围的网络',
                            style: theme.textTheme.titleMedium,
                          ),
                        ),
                        FilledButton.tonalIcon(
                          onPressed: scanning ? null : network.scan,
                          icon: scanning
                              ? const SizedBox(
                                  width: 16,
                                  height: 16,
                                  child: CircularProgressIndicator(
                                    strokeWidth: 2,
                                  ),
                                )
                              : const Icon(Icons.refresh, size: 18),
                          label: Text(scanning ? '正在扫描…' : '扫描'),
                        ),
                      ],
                    ),
                    if (error != null) ...[
                      const SizedBox(height: 12),
                      Container(
                        padding: const EdgeInsets.all(12),
                        decoration: BoxDecoration(
                          color: scheme.errorContainer,
                          borderRadius: BorderRadius.circular(12),
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              error,
                              style: TextStyle(color: scheme.onErrorContainer),
                            ),
                            if (network.scanProblem case final problem?
                                when problem.fixable)
                              WifiFix(
                                compact: true,
                                problem: problem,
                                host: host,
                                onDone: network.scan,
                              ),
                          ],
                        ),
                      ),
                    ],
                    if (scan == null && error == null)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 32),
                        child: Column(
                          children: [
                            Icon(
                              Icons.radar,
                              size: 40,
                              color: scheme.outlineVariant,
                            ),
                            const SizedBox(height: 8),
                            Text(
                              '点「扫描」查看周围的网络和信道占用，需要几秒钟。',
                              style: theme.textTheme.bodyMedium?.copyWith(
                                color: scheme.onSurfaceVariant,
                              ),
                            ),
                          ],
                        ),
                      ),
                    if (scan != null) ...[
                      const SizedBox(height: 12),
                      for (final plan in scan.plans) ...[
                        _PlanCard(
                          plan: plan,
                          networks: scan.networks
                              .where((n) => n.band == plan.band)
                              .length,
                          currentChannel:
                              current != null && current.band == plan.band
                              ? current.channel
                              : null,
                        ),
                        const SizedBox(height: 12),
                      ],
                      Card(
                        margin: EdgeInsets.zero,
                        clipBehavior: Clip.antiAlias,
                        child: Column(
                          children: [
                            for (final (i, n) in scan.networks.indexed) ...[
                              if (i > 0) const Divider(height: 1, indent: 72),
                              _NetworkTile(
                                network: n,
                                isCurrent:
                                    current != null && current.bssid == n.bssid,
                              ),
                            ],
                          ],
                        ),
                      ),
                      const SizedBox(height: 8),
                      Text(
                        '扫描用时 ${(scan.durationMs.toInt() / 100).round() / 10} 秒',
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                      ),
                      // Such as the system limiting how often an app may ask.
                      if (network.scanNote case final note?)
                        Padding(
                          padding: const EdgeInsets.only(top: 4),
                          child: Text(
                            note,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: scheme.onSurfaceVariant,
                            ),
                          ),
                        ),
                    ],
                  ],
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

class _PlanCard extends StatelessWidget {
  const _PlanCard({
    required this.plan,
    required this.networks,
    required this.currentChannel,
  });

  final ChannelPlan plan;
  final int networks;
  final int? currentChannel;

  String get _advice {
    final recommended = plan.recommended;
    if (recommended == 0) return '这一频段没有可用信道';
    final current = currentChannel;
    if (current == null) {
      return '推荐信道 $recommended';
    }
    if (current == recommended) return '当前使用信道 $current，已是最佳选择';
    return '推荐信道 $recommended（当前使用 $current）';
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              '${bandLabel(plan.band)} · $networks 个网络',
              style: theme.textTheme.titleSmall,
            ),
            const SizedBox(height: 2),
            Text(
              _advice,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 8),
            ChannelChart(plan: plan, currentChannel: currentChannel),
            const SizedBox(height: 6),
            Row(
              children: [
                if (currentChannel != null)
                  _Swatch(
                    color: theme.colorScheme.primary,
                    label: '当前信道 $currentChannel',
                  ),
                if (currentChannel != null) const SizedBox(width: 16),
                _Swatch(
                  color: theme.colorScheme.tertiary,
                  label: '推荐信道 ${plan.recommended}',
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// A colour square with its meaning, for the chart legend.
class _Swatch extends StatelessWidget {
  const _Swatch({required this.color, required this.label});

  final Color color;
  final String label;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Container(
          width: 10,
          height: 10,
          decoration: BoxDecoration(
            color: color,
            borderRadius: BorderRadius.circular(2),
          ),
        ),
        const SizedBox(width: 6),
        Text(
          label,
          style: theme.textTheme.bodySmall?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      ],
    );
  }
}

class _NetworkTile extends StatelessWidget {
  const _NetworkTile({required this.network, required this.isCurrent});

  final WlanNetwork network;
  final bool isCurrent;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final n = network;
    final details = [
      '${bandLabel(n.band)} 信道 ${n.channel}',
      '${n.rssi} dBm',
      phyLabel(n.phy),
      if (n.auth.isNotEmpty) '${n.auth} · ${n.cipher}',
    ];
    return ListTile(
      leading: SizedBox(
        width: 48,
        child: Column(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            Icon(Icons.wifi, color: signalColor(scheme, n.signal)),
            Text(
              '${n.signal}%',
              style: theme.textTheme.labelSmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
      ),
      title: Row(
        children: [
          Flexible(
            child: Text(
              n.ssid.isEmpty ? '隐藏网络' : n.ssid,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.titleMedium,
            ),
          ),
          const SizedBox(width: 8),
          if (isCurrent) const Tag('当前'),
          if (n.hasProfile) const Tag('已保存'),
        ],
      ),
      subtitle: Text(
        details.join(' · '),
        overflow: TextOverflow.ellipsis,
        style: theme.textTheme.bodySmall?.copyWith(
          color: scheme.onSurfaceVariant,
        ),
      ),
    );
  }
}
