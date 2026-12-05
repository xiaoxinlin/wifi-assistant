import 'package:material_ui/material_ui.dart';

import '../../../core/tools_controller.dart';
import '../../../src/rust/api/model.dart';
import 'tool_panel.dart';

/// Diagnosis tab: the checks that find out why the network misbehaves,
/// and what to do about it.
class DiagnoseTab extends StatelessWidget {
  const DiagnoseTab({super.key, required this.diagnose});

  final DiagnoseController diagnose;

  @override
  Widget build(BuildContext context) {
    return ToolBody(
      children: [
        ToolHeader(
          run: diagnose,
          onRun: diagnose.start,
          label: '开始诊断',
          canStop: false,
          fields: const Text(
            '依次检查网络连接、网关、域名解析、外网连通、网页访问和 Wi-Fi，'
            '大约 5 秒。',
          ),
          hint: const Text('发现问题时，每项检查后面会给出处理建议。'),
        ),
        ListenableBuilder(
          listenable: diagnose,
          builder: (context, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (diagnose.isDone) ...[
                const SizedBox(height: 12),
                _Verdict(
                  summary: diagnose.summary,
                  status: diagnose.worstStatus,
                ),
              ],
              if (diagnose.checks.isNotEmpty) ...[
                const SizedBox(height: 12),
                Card(
                  margin: EdgeInsets.zero,
                  child: Column(
                    children: [
                      for (final (i, check) in diagnose.checks.indexed) ...[
                        if (i > 0) const Divider(height: 1, indent: 16),
                        _CheckTile(check),
                      ],
                    ],
                  ),
                ),
              ],
              if (diagnose.isRunning) ...[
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
                      Text('正在检查…'),
                    ],
                  ),
                ),
              ] else if (diagnose.checks.isEmpty && diagnose.error == null) ...[
                const SizedBox(height: 8),
                const IdleHint(
                  '点「开始诊断」，自动找出上不了网、解析慢、丢包等原因。',
                  icon: Icons.troubleshoot,
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

/// The closing line of a diagnosis, coloured by how bad it went.
class _Verdict extends StatelessWidget {
  const _Verdict({required this.summary, required this.status});

  final String summary;
  final String status;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final (color, ink) = switch (status) {
      'ok' => (const Color(0x142E9E5B), const Color(0xFF2E9E5B)),
      'warn' => (const Color(0x14E0952B), const Color(0xFFB8761B)),
      _ => (scheme.errorContainer, scheme.onErrorContainer),
    };
    return Container(
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: color,
        borderRadius: BorderRadius.circular(12),
      ),
      child: Text(
        summary,
        style: Theme.of(context).textTheme.titleSmall?.copyWith(color: ink),
      ),
    );
  }
}

class _CheckTile extends StatelessWidget {
  const _CheckTile(this.check);

  final DiagnoseCheck check;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final (icon, color) = switch (check.status) {
      'ok' => (Icons.check_circle_outline, const Color(0xFF2E9E5B)),
      'warn' => (Icons.warning_amber, const Color(0xFFE0952B)),
      _ => (Icons.cancel_outlined, theme.colorScheme.error),
    };
    return ListTile(
      leading: Icon(icon, color: color),
      title: Text(check.title, style: theme.textTheme.titleMedium),
      subtitle: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(check.detail),
          if (check.advice.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text('建议：${check.advice}', style: TextStyle(color: color)),
            ),
        ],
      ),
    );
  }
}
