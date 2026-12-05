import 'package:material_ui/material_ui.dart';

import '../../../core/tools_controller.dart';
import '../../tools_format.dart';
import '../../widgets/info_card.dart';
import '../../../src/rust/api/model.dart';
import 'tool_panel.dart';

/// Traceroute tab: the routers a packet passes on its way to a host.
class TraceTab extends StatefulWidget {
  const TraceTab({super.key, required this.trace});

  final TraceController trace;

  @override
  State<TraceTab> createState() => _TraceTabState();
}

class _TraceTabState extends State<TraceTab> {
  final _host = TextEditingController();

  static const _hopLimits = [12, 20, 30, 64];

  @override
  void dispose() {
    _host.dispose();
    super.dispose();
  }

  void _run() => widget.trace.start(_host.text);

  @override
  Widget build(BuildContext context) {
    final trace = widget.trace;
    final theme = Theme.of(context);
    return ToolBody(
      children: [
        ToolHeader(
          run: trace,
          onRun: _run,
          fields: Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: HostField(
                  controller: _host,
                  label: '域名或 IP 地址',
                  onSubmitted: () {
                    if (!trace.isRunning) _run();
                  },
                ),
              ),
              const SizedBox(width: 12),
              SizedBox(
                width: 140,
                child: PickField<int>(
                  label: '最大跳数',
                  value: trace.maxHops,
                  items: [for (final limit in _hopLimits) (limit, '$limit 跳')],
                  onPicked: (limit) => setState(() => trace.maxHops = limit),
                ),
              ),
            ],
          ),
          hint: const Text(
            '每一跳探测 3 次。标为「无响应」的路由器不回答这类探测，'
            '属常见情况，不代表线路不通。',
          ),
        ),
        ListenableBuilder(
          listenable: trace,
          builder: (context, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (trace.hops.isEmpty && !trace.isRunning) ...[
                const SizedBox(height: 8),
                const IdleHint(
                  '输入地址后点「开始」，看数据包到目标要经过哪些路由器。',
                  icon: Icons.route,
                ),
              ],
              if (trace.hops.isNotEmpty) ...[
                const SizedBox(height: 12),
                _HopTable(hops: trace.hops),
              ],
              if (trace.isRunning) ...[
                const SizedBox(height: 12),
                const Padding(
                  padding: EdgeInsets.symmetric(vertical: 4),
                  child: Row(
                    children: [
                      SizedBox(
                        width: 14,
                        height: 14,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      ),
                      SizedBox(width: 8),
                      Text('正在探测…'),
                    ],
                  ),
                ),
              ] else if (trace.hops.isNotEmpty &&
                  trace.reached == null &&
                  trace.error == null) ...[
                const SizedBox(height: 8),
                Text(
                  trace.isStopped
                      ? '已停止，目标还没有回答。'
                      : '在 ${trace.hops.length} 跳内没有到达目标：路径可能更长，'
                            '或目标不回答这类探测。',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

class _HopTable extends StatelessWidget {
  const _HopTable({required this.hops});

  final List<TraceHop> hops;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final header = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
        child: Table(
          defaultVerticalAlignment: TableCellVerticalAlignment.middle,
          columnWidths: const {0: FixedColumnWidth(36), 1: FlexColumnWidth()},
          children: [
            TableRow(
              children: [
                Text('跳', style: header),
                Text('地址', style: header),
                Text('延时（3 次）', style: header),
              ],
            ),
            for (final hop in hops)
              TableRow(
                children: [
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 6),
                    child: Text(
                      '${hop.hop}',
                      style: theme.textTheme.titleSmall?.copyWith(
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      if (hop.addresses.isEmpty)
                        Text(
                          '无响应',
                          style: theme.textTheme.bodyMedium?.copyWith(
                            color: theme.colorScheme.onSurfaceVariant,
                          ),
                        )
                      else
                        for (final address in hop.addresses)
                          SelectableText(
                            address,
                            style: theme.textTheme.bodyMedium?.copyWith(
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                      if (hop.reached) ...[
                        const SizedBox(height: 4),
                        const Tag('目标'),
                      ],
                    ],
                  ),
                  Text(
                    [for (final rtt in hop.rttsMs) rttLabel(rtt)].join('  '),
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: hop.addresses.isEmpty
                          ? theme.colorScheme.error
                          : null,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}
