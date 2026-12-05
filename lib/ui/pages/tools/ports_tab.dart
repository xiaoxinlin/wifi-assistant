import 'package:material_ui/material_ui.dart';

import '../../../core/tools_controller.dart';
import '../../tools_format.dart';
import 'tool_panel.dart';

/// Port scan tab: which ports of a host accept connections.
class PortsTab extends StatefulWidget {
  const PortsTab({super.key, required this.ports});

  final PortScanController ports;

  @override
  State<PortsTab> createState() => _PortsTabState();
}

class _PortsTabState extends State<PortsTab> {
  final _host = TextEditingController();
  final _ports = TextEditingController(text: 'top');

  static const _presets = [
    ('常见 30 个', 'top'),
    ('1-1024', '1-1024'),
    ('1-65535', '1-65535'),
    ('80,443,8080', '80,443,8080'),
  ];

  @override
  void dispose() {
    _host.dispose();
    _ports.dispose();
    super.dispose();
  }

  void _run() => widget.ports.start(_host.text, _ports.text);

  @override
  Widget build(BuildContext context) {
    final ports = widget.ports;
    final theme = Theme.of(context);
    final spec = _ports.text.trim();
    return ToolBody(
      children: [
        ToolHeader(
          run: ports,
          onRun: _run,
          fields: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              HostField(
                controller: _host,
                label: '域名或 IP 地址',
                onSubmitted: () {
                  if (!ports.isRunning) _run();
                },
              ),
              const SizedBox(height: 8),
              TextField(
                controller: _ports,
                onChanged: (_) => setState(() {}),
                textInputAction: TextInputAction.go,
                onSubmitted: (_) {
                  if (!ports.isRunning) _run();
                },
                decoration: const InputDecoration(
                  labelText: '端口',
                  hintText: 'top（常见端口）、80,443 或 1-1024',
                ),
              ),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                children: [
                  for (final (label, value) in _presets)
                    ChoiceChip(
                      label: Text(label),
                      selected: spec == value,
                      onSelected: (_) => setState(() => _ports.text = value),
                    ),
                ],
              ),
            ],
          ),
          hint: const Text('范围越大越慢：1-65535 约需一两分钟。只扫描你有权访问的设备。'),
        ),
        ListenableBuilder(
          listenable: ports,
          builder: (context, _) {
            // In the builder: the list follows every event of the scan.
            final open = List.of(ports.open)..sort();
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (ports.total > 0) ...[
                  const SizedBox(height: 12),
                  Card(
                    margin: EdgeInsets.zero,
                    child: Padding(
                      padding: const EdgeInsets.all(16),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Row(
                            children: [
                              Expanded(
                                child: Text(
                                  ports.isDone && ports.isStopped
                                      ? '已扫描 ${ports.scanned} / ${ports.total}，已停止'
                                      : ports.isDone
                                      ? '扫描 ${ports.total} 个端口，用时 '
                                            '${(ports.durationMs! / 100).round() / 10} 秒'
                                      : '已扫描 ${ports.scanned} / ${ports.total}',
                                ),
                              ),
                              Text(
                                '开放 ${ports.open.length}',
                                style: theme.textTheme.titleSmall,
                              ),
                            ],
                          ),
                          const SizedBox(height: 8),
                          LinearProgressIndicator(
                            value: ports.scanned / ports.total,
                          ),
                        ],
                      ),
                    ),
                  ),
                ],
                if (open.isNotEmpty) ...[
                  const SizedBox(height: 12),
                  Card(
                    margin: EdgeInsets.zero,
                    child: Column(
                      children: [
                        for (final (i, port) in open.indexed) ...[
                          if (i > 0) const Divider(height: 1, indent: 72),
                          ListTile(
                            dense: true,
                            leading: SizedBox(
                              width: 56,
                              child: Text(
                                '$port',
                                style: theme.textTheme.titleSmall?.copyWith(
                                  fontFeatures: const [
                                    FontFeature.tabularFigures(),
                                  ],
                                ),
                              ),
                            ),
                            title: Text(
                              portService(port).isEmpty
                                  ? '未知服务'
                                  : portService(port),
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ] else if (ports.isDone) ...[
                  const SizedBox(height: 12),
                  Text(
                    '没有发现开放的端口。',
                    style: theme.textTheme.bodyMedium?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ],
                if (ports.total == 0 && !ports.isRunning) ...[
                  const SizedBox(height: 8),
                  const IdleHint(
                    '输入地址后点「开始」，看这台设备开放了哪些端口。',
                    icon: Icons.select_all,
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
