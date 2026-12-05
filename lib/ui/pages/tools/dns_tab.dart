import 'package:material_ui/material_ui.dart';

import '../../../core/tools_controller.dart';
import '../../tools_format.dart';
import '../../../src/rust/api/model.dart';
import '../../widgets/error_banner.dart';
import 'tool_panel.dart';

/// DNS tab: what several resolvers answer for one name, side by side.
class DnsTab extends StatefulWidget {
  const DnsTab({super.key, required this.dns});

  final DnsController dns;

  @override
  State<DnsTab> createState() => _DnsTabState();
}

class _DnsTabState extends State<DnsTab> {
  final _name = TextEditingController();
  String _type = 'A';

  /// Asked by default: whatever the system uses, and one public resolver
  /// to compare it with.
  final _servers = <String>{'system', '223.5.5.5'};

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _query() =>
      widget.dns.query(_name.text, _type, List.unmodifiable(_servers));

  @override
  Widget build(BuildContext context) {
    final dns = widget.dns;
    final theme = Theme.of(context);
    return ToolBody(
      children: [
        ToolHeader(
          run: dns,
          onRun: _query,
          label: '查询',
          fields: Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: TextField(
                  controller: _name,
                  textInputAction: TextInputAction.go,
                  onSubmitted: (_) => _query(),
                  decoration: const InputDecoration(
                    labelText: '域名',
                    hintText: '如 www.baidu.com；查 PTR 时填 IP 地址',
                  ),
                ),
              ),
              const SizedBox(width: 12),
              SizedBox(
                width: 128,
                child: PickField<String>(
                  label: '记录类型',
                  value: _type,
                  items: [for (final type in dnsRecordTypes) (type, type)],
                  onPicked: (type) => setState(() => _type = type),
                ),
              ),
            ],
          ),
          hint: const Text(
            '同一次查询发给下面选中的每个服务器，比较各自的答案和耗时；'
            '最后两个走 HTTPS（DoH），其它走普通 UDP。',
          ),
        ),
        const SizedBox(height: 12),
        Card(
          margin: EdgeInsets.zero,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('对比的服务器', style: theme.textTheme.titleSmall),
                const SizedBox(height: 8),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    for (final (value, label) in dnsServers)
                      FilterChip(
                        label: Text(label),
                        tooltip: value,
                        selected: _servers.contains(value),
                        onSelected: (on) => setState(() {
                          if (on) {
                            _servers.add(value);
                          } else {
                            _servers.remove(value);
                          }
                        }),
                      ),
                  ],
                ),
              ],
            ),
          ),
        ),
        ListenableBuilder(
          listenable: dns,
          builder: (context, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (dns.isRunning) ...[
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
                      Text('正在查询…'),
                    ],
                  ),
                ),
              ],
              for (final result in dns.results) ...[
                const SizedBox(height: 12),
                _AnswerCard(result: result, query: dns.name),
              ],
              if (dns.results.isEmpty &&
                  !dns.isRunning &&
                  dns.error == null) ...[
                const SizedBox(height: 8),
                const IdleHint(
                  '输入域名后点「查询」，看各个 DNS 服务器各返回了什么记录。',
                  icon: Icons.public,
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

/// What one server answered.
class _AnswerCard extends StatelessWidget {
  const _AnswerCard({required this.result, required this.query});

  final DnsResult result;
  final String query;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final error = result.error;
    return Card(
      margin: EdgeInsets.zero,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ListTile(
            dense: true,
            title: Text(
              dnsServerLabel(result.server),
              style: theme.textTheme.titleSmall,
            ),
            subtitle: isSystemDns(result.server)
                ? null
                : Text(
                    result.server,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
            trailing: switch (result.rttMs) {
              final rtt? => Text(
                '$rtt ms',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
              null => null,
            },
          ),
          if (error case final error?)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
              child: ErrorBanner(error),
            )
          else if (result.records.isEmpty)
            const Padding(
              padding: EdgeInsets.fromLTRB(16, 0, 16, 12),
              child: Text('没有记录'),
            )
          else
            for (final record in result.records)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    SelectableText(
                      record.data,
                      style: theme.textTheme.bodyMedium,
                    ),
                    Text(
                      [
                        record.rtype,
                        'TTL ${record.ttl}',
                        // The record's owner, when it is not what was asked.
                        if (record.name != query &&
                            !record.name.startsWith(query))
                          record.name,
                      ].join(' · '),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
        ],
      ),
    );
  }
}
