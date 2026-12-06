import 'package:material_ui/material_ui.dart';

import '../../../core/host_controller.dart';
import '../../../core/network_controller.dart';
import '../../charts/signal_chart.dart';
import '../../wifi_format.dart';
import '../../widgets/info_card.dart';
import 'wifi_guide.dart';

/// The network the adapter is on, and how its signal behaves.
class ConnectionTab extends StatelessWidget {
  const ConnectionTab({super.key, required this.network, required this.host});

  final NetworkController network;

  /// Grants what is missing and opens what is switched off.
  final HostController host;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return ListenableBuilder(
      listenable: network,
      builder: (context, _) {
        final connection = network.connection;
        if (connection == null) {
          return Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(Icons.wifi_off, size: 48, color: scheme.outline),
                const SizedBox(height: 12),
                Text(
                  network.connectionError ?? 'Wi-Fi 未连接到网络',
                  style: theme.textTheme.bodyLarge,
                  textAlign: TextAlign.center,
                ),
                // The matter is the user's to clear: a permission, a switch.
                if (network.connectionProblem case final problem?
                    when problem.fixable) ...[
                  const SizedBox(height: 12),
                  WifiFix(problem: problem, host: host, onDone: network.load),
                ],
                const SizedBox(height: 12),
                OutlinedButton.icon(
                  onPressed: network.refreshConnection,
                  icon: const Icon(Icons.refresh),
                  label: const Text('重新检测'),
                ),
              ],
            ),
          );
        }
        final sampling = network.isSampling;
        final samples = network.samples;
        final stats = signalStats(samples);
        // What the platform left out is not shown as a dangling dot.
        final security = connection.cipher.isEmpty
            ? connection.auth
            : '${connection.auth} · ${connection.cipher}';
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
                    Card(
                      margin: EdgeInsets.zero,
                      child: Padding(
                        padding: const EdgeInsets.all(16),
                        child: Row(
                          children: [
                            Icon(
                              Icons.wifi,
                              size: 56,
                              color: signalColor(scheme, connection.signal),
                            ),
                            const SizedBox(width: 16),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    connection.ssid.isEmpty
                                        ? '隐藏网络'
                                        : connection.ssid,
                                    style: theme.textTheme.headlineSmall,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  const SizedBox(height: 4),
                                  Text(
                                    '${signalWord(connection.signal)} · 信号 ${connection.signal}% · ${connection.rssi} dBm',
                                  ),
                                  const SizedBox(height: 2),
                                  Text(
                                    '${channelLabel(connection)} · ${rateLabel(connection.rxRateKbps)}',
                                    style: theme.textTheme.bodySmall?.copyWith(
                                      color: scheme.onSurfaceVariant,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            const SizedBox(width: 12),
                            FilledButton.tonalIcon(
                              onPressed: sampling
                                  ? network.stopSampling
                                  : network.startSampling,
                              icon: Icon(
                                sampling ? Icons.pause : Icons.play_arrow,
                              ),
                              label: Text(sampling ? '暂停记录' : '记录信号'),
                            ),
                          ],
                        ),
                      ),
                    ),
                    const SizedBox(height: 16),
                    Card(
                      margin: EdgeInsets.zero,
                      child: Padding(
                        padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Row(
                              children: [
                                Text('信号曲线', style: theme.textTheme.titleSmall),
                                const SizedBox(width: 8),
                                if (samples.isNotEmpty)
                                  Text(
                                    '当前 ${stats.current}% · 平均 ${stats.average.round()}% · 最低 ${stats.lowest}%',
                                    style: theme.textTheme.bodySmall?.copyWith(
                                      color: scheme.onSurfaceVariant,
                                    ),
                                  ),
                              ],
                            ),
                            const SizedBox(height: 8),
                            SignalChart(samples: samples),
                            if (samples.isEmpty)
                              Padding(
                                padding: const EdgeInsets.only(top: 8),
                                child: Text(
                                  sampling
                                      ? '正在等待第一个读数…'
                                      : '点「记录信号」开始记录，每秒一个读数，最多保留 3 分钟。',
                                  style: theme.textTheme.bodySmall?.copyWith(
                                    color: scheme.onSurfaceVariant,
                                  ),
                                ),
                              ),
                          ],
                        ),
                      ),
                    ),
                    const SizedBox(height: 16),
                    InfoCard(
                      title: '连接详情',
                      rows: [
                        ('BSSID', connection.bssid),
                        ('频段与信道', channelLabel(connection)),
                        ('协议', phyLabel(connection.phy)),
                        (
                          '链接速率',
                          '接收 ${rateLabel(connection.rxRateKbps)} · 发送 ${rateLabel(connection.txRateKbps)}',
                        ),
                        ('安全性', security),
                        ('无线网卡', connection.interfaceName),
                        if (connection.profile.isNotEmpty)
                          ('配置文件', connection.profile),
                      ],
                    ),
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
