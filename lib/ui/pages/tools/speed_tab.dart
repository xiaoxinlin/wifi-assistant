import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../../core/tools_controller.dart';
import '../../charts/speed_chart.dart';
import '../../tools_format.dart';
import 'tool_panel.dart';

/// Speed-test tab: latency, download and upload speed.
class SpeedTab extends StatefulWidget {
  const SpeedTab({super.key, required this.speed});

  final SpeedController speed;

  @override
  State<SpeedTab> createState() => _SpeedTabState();
}

class _SpeedTabState extends State<SpeedTab> {
  @override
  void initState() {
    super.initState();
    // First built when the tab is opened, so nothing is asked of the core
    // before that.
    unawaited(widget.speed.loadNodes());
  }

  @override
  Widget build(BuildContext context) {
    final speed = widget.speed;
    return ToolBody(
      children: [
        ToolHeader(
          run: speed,
          onRun: speed.start,
          label: '开始测速',
          fields: ListenableBuilder(
            listenable: speed,
            builder: (context, _) => Text(
              '节点：${speed.node?.name ?? '默认'}',
              style: Theme.of(context).textTheme.titleMedium,
            ),
          ),
          hint: const Text(
            '先测延迟，再下载 10 秒、上传 10 秒，各用 4 个连接，约半分钟；'
            '期间带宽会被占满。',
          ),
        ),
        ListenableBuilder(
          listenable: speed,
          builder: (context, _) {
            final theme = Theme.of(context);
            final result = speed.result;
            final measuring =
                speed.phase == 'download' || speed.phase == 'upload';
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (speed.phase.isEmpty) ...[
                  const SizedBox(height: 8),
                  const IdleHint(
                    '点「开始测速」测量当前网络的延迟、下载和上传速度。',
                    icon: Icons.speed,
                  ),
                ],
                // While it runs, the number of the moment; the outcome below
                // says the rest, so the gauge steps aside when it is over.
                if (speed.phase.isNotEmpty && speed.phase != 'done') ...[
                  const SizedBox(height: 12),
                  Card(
                    margin: EdgeInsets.zero,
                    child: Padding(
                      padding: const EdgeInsets.all(16),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            speed.isStopped
                                ? '已停止'
                                : speedPhaseLabel(speed.phase),
                            style: theme.textTheme.bodyMedium?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                          const SizedBox(height: 4),
                          Text(
                            measuring ? mbpsLabel(speed.mbps) : '—',
                            style: theme.textTheme.displaySmall?.copyWith(
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                          const SizedBox(height: 12),
                          LinearProgressIndicator(value: speed.progress),
                        ],
                      ),
                    ),
                  ),
                ],
                if (speed.samples.length > 1) ...[
                  const SizedBox(height: 12),
                  SpeedChart(samples: speed.samples, split: speed.split),
                ],
                if (result case final result?) ...[
                  const SizedBox(height: 12),
                  StatTiles(
                    children: [
                      StatTile('延迟', '${result.pingMs} ms'),
                      StatTile('下载', mbpsLabel(result.downloadMbps)),
                      StatTile('上传', mbpsLabel(result.uploadMbps)),
                    ],
                  ),
                  const SizedBox(height: 4),
                  Text(
                    '结果随节点位置和时段变化，仅供参考。',
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ],
              ],
            );
          },
        ),
      ],
    );
  }
}
