import 'package:material_ui/material_ui.dart';

import '../../../core/tools_controller.dart';
import '../../charts/rtt_chart.dart';
import '../../tools_format.dart';
import '../../widgets/info_card.dart';
import 'tool_panel.dart';

/// Ping tab: the delay and the loss of a host.
class PingTab extends StatefulWidget {
  const PingTab({super.key, required this.ping});

  final PingController ping;

  @override
  State<PingTab> createState() => _PingTabState();
}

class _PingTabState extends State<PingTab> {
  final _host = TextEditingController();

  @override
  void dispose() {
    _host.dispose();
    super.dispose();
  }

  void _run() => widget.ping.start(_host.text);

  @override
  Widget build(BuildContext context) {
    final ping = widget.ping;
    return ToolBody(
      children: [
        ToolHeader(
          run: ping,
          onRun: _run,
          fields: HostField(
            controller: _host,
            label: '域名或 IP 地址',
            onSubmitted: () {
              if (!ping.isRunning) _run();
            },
          ),
          hint: Text(
            '每隔 1 秒发一次，共 ${ping.count} 次；「<1 ms」表示不到 1 毫秒，'
            '「超时」表示没有回应。',
          ),
        ),
        ListenableBuilder(
          listenable: ping,
          builder: (context, _) {
            final theme = Theme.of(context);
            final stats = pingStats(ping.replies);
            // Without an answer there is no time to show.
            String time(int ms) => stats.received == 0 ? '—' : rttLabel(ms);
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (!ping.isRunning && ping.replies.isEmpty) ...[
                  const SizedBox(height: 8),
                  const IdleHint(
                    '输入地址后点「开始」，看延时和丢包。',
                    icon: Icons.network_ping,
                  ),
                ],
                // The title shows from the first moment of a run, so it is
                // plain what is being pinged and that it is under way.
                if (ping.isRunning ||
                    ping.isStopped ||
                    ping.replies.isNotEmpty) ...[
                  const SizedBox(height: 12),
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          'Ping ${ping.address.isEmpty ? ping.host : ping.address}',
                          style: theme.textTheme.titleMedium,
                        ),
                      ),
                      if (ping.isRunning)
                        Tag(ping.isStopped ? '正在停止…' : '进行中')
                      else if (ping.isStopped)
                        const Tag('已停止'),
                    ],
                  ),
                ],
                if (ping.replies.isNotEmpty) ...[
                  const SizedBox(height: 12),
                  StatTiles(
                    children: [
                      StatTile('已发送', '${stats.sent}'),
                      StatTile('已接收', '${stats.received}'),
                      StatTile(
                        '丢包率',
                        '${stats.lossPercent}%',
                        alarm: stats.lossPercent > 0,
                      ),
                      StatTile('最短', time(stats.minMs)),
                      StatTile('平均', time(stats.avgMs)),
                      StatTile('最长', time(stats.maxMs)),
                    ],
                  ),
                  const SizedBox(height: 12),
                  RttChart(times: [for (final r in ping.replies) r.rttMs]),
                  const SizedBox(height: 12),
                  Card(
                    margin: EdgeInsets.zero,
                    child: Column(
                      children: [
                        for (final (i, reply) in ping.replies.indexed) ...[
                          if (i > 0) const Divider(height: 1, indent: 56),
                          // Ten of these follow one another, so the rows
                          // stay as short as the text allows.
                          Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 16,
                              vertical: 6,
                            ),
                            child: Row(
                              children: [
                                SizedBox(
                                  width: 40,
                                  child: Text(
                                    '#${reply.seq}',
                                    style: theme.textTheme.titleSmall,
                                  ),
                                ),
                                Expanded(
                                  child: Text(
                                    rttLabel(reply.rttMs),
                                    style: theme.textTheme.titleSmall?.copyWith(
                                      color: reply.rttMs == null
                                          ? theme.colorScheme.error
                                          : null,
                                    ),
                                  ),
                                ),
                                if (reply.ttl > 0) Tag('TTL ${reply.ttl}'),
                              ],
                            ),
                          ),
                        ],
                      ],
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
