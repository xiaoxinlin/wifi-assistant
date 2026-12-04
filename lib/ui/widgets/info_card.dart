import 'package:material_ui/material_ui.dart';

/// A titled list of label/value rows, used by the detail pages.
class InfoCard extends StatelessWidget {
  const InfoCard({
    super.key,
    required this.title,
    required this.rows,
    this.child,
  });

  final String title;
  final List<(String, String)> rows;

  /// Extra content under the rows.
  final Widget? child;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Card(
      margin: EdgeInsets.zero,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Text(
              title,
              style: theme.textTheme.titleSmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ),
          for (final (i, (label, value)) in rows.indexed) ...[
            if (i > 0) const Divider(height: 1, indent: 16),
            ListTile(
              dense: true,
              title: Text(label),
              subtitle: SelectableText(value),
            ),
          ],
          if (child != null)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
              child: child,
            ),
        ],
      ),
    );
  }
}

/// A small coloured label next to a title.
class Tag extends StatelessWidget {
  const Tag(this.text, {super.key, this.warning = false});

  final String text;

  /// Error colour instead of the accent colour.
  final bool warning;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final color = warning ? scheme.error : scheme.tertiary;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.14),
        borderRadius: BorderRadius.circular(6),
      ),
      child: Text(
        text,
        style: TextStyle(fontSize: 11, color: color, height: 1.3),
      ),
    );
  }
}
