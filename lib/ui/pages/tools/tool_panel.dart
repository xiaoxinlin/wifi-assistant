import 'package:material_ui/material_ui.dart';

import '../../../core/tool_run.dart';
import '../../widgets/error_banner.dart';

/// The scrolling column every tool tab fills, centred and no wider than
/// the content of the other pages.
class ToolBody extends StatelessWidget {
  const ToolBody({super.key, required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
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
              children: children,
            ),
          ),
        ),
      ],
    );
  }
}

/// The first card of a tool tab: what to fill in, the button that starts
/// or stops the run, and how the last run failed if it did.
class ToolHeader extends StatelessWidget {
  const ToolHeader({
    super.key,
    required this.run,
    required this.onRun,
    required this.fields,
    this.label = '开始',
    this.hint,
    this.canStop = true,
  });

  final ToolRun run;
  final VoidCallback onRun;

  /// The inputs; they take all the width the button leaves.
  final Widget fields;
  final String label;
  final Widget? hint;

  /// False for a run that cannot be interrupted once started.
  final bool canStop;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final button = RunButton(
      run: run,
      onRun: onRun,
      label: label,
      canStop: canStop,
    );
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            LayoutBuilder(
              builder: (context, constraints) {
                // A narrow window gets the button under the fields.
                if (constraints.maxWidth < 520) {
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      fields,
                      const SizedBox(height: 12),
                      Align(alignment: Alignment.centerRight, child: button),
                    ],
                  );
                }
                return Row(
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: [
                    Expanded(child: fields),
                    const SizedBox(width: 12),
                    button,
                  ],
                );
              },
            ),
            if (hint case final hint?) ...[
              const SizedBox(height: 8),
              DefaultTextStyle.merge(
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
                child: hint,
              ),
            ],
            ListenableBuilder(
              listenable: run,
              builder: (context, _) {
                final error = run.error;
                if (error == null) return const SizedBox.shrink();
                return Padding(
                  padding: const EdgeInsets.only(top: 12),
                  child: ErrorBanner(error),
                );
              },
            ),
          ],
        ),
      ),
    );
  }
}

/// Starts a run, or stops the one going: the same button either way.
class RunButton extends StatelessWidget {
  const RunButton({
    super.key,
    required this.run,
    required this.onRun,
    this.label = '开始',
    this.canStop = true,
  });

  final ToolRun run;
  final VoidCallback onRun;
  final String label;

  /// False for a run that cannot be interrupted once started.
  final bool canStop;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: run,
      builder: (context, _) => !run.isRunning
          ? FilledButton.tonalIcon(
              onPressed: onRun,
              icon: const Icon(Icons.play_arrow, size: 18),
              label: Text(label),
            )
          : canStop
          ? OutlinedButton.icon(
              onPressed: run.stop,
              icon: const SizedBox(
                width: 14,
                height: 14,
                child: CircularProgressIndicator(strokeWidth: 2),
              ),
              label: const Text('停止'),
            )
          : FilledButton.tonalIcon(
              onPressed: null,
              icon: const SizedBox(
                width: 14,
                height: 14,
                child: CircularProgressIndicator(strokeWidth: 2),
              ),
              label: const Text('进行中…'),
            ),
    );
  }
}

/// Where a host name or address goes. Enter starts the tool.
class HostField extends StatelessWidget {
  const HostField({
    super.key,
    required this.controller,
    required this.label,
    required this.onSubmitted,
  });

  final TextEditingController controller;
  final String label;
  final VoidCallback onSubmitted;

  @override
  Widget build(BuildContext context) {
    return TextField(
      controller: controller,
      textInputAction: TextInputAction.go,
      onSubmitted: (_) => onSubmitted(),
      decoration: InputDecoration(
        labelText: label,
        hintText: '如 192.168.1.1 或 www.baidu.com',
      ),
    );
  }
}

/// One of a few fixed choices, drawn like the text fields beside it.
class PickField<T> extends StatelessWidget {
  const PickField({
    super.key,
    required this.label,
    required this.value,
    required this.items,
    required this.onPicked,
  });

  final String label;

  /// The choice in force.
  final T value;

  /// What can be picked, with what to call it.
  final List<(T, String)> items;
  final ValueChanged<T> onPicked;

  @override
  Widget build(BuildContext context) {
    return InputDecorator(
      decoration: InputDecoration(
        labelText: label,
        contentPadding: const EdgeInsets.only(top: 8),
      ),
      child: DropdownButtonHideUnderline(
        child: DropdownButton<T>(
          value: value,
          isExpanded: true,
          isDense: true,
          items: [
            for (final (item, text) in items)
              DropdownMenuItem<T>(value: item, child: Text(text)),
          ],
          onChanged: (picked) {
            if (picked != null) onPicked(picked);
          },
        ),
      ),
    );
  }
}

/// What a tab says before anything was run.
class IdleHint extends StatelessWidget {
  const IdleHint(this.text, {super.key, this.icon = Icons.handyman_outlined});

  final String text;
  final IconData icon;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 40),
      child: Column(
        children: [
          Icon(icon, size: 40, color: theme.colorScheme.outlineVariant),
          const SizedBox(height: 8),
          Text(
            text,
            textAlign: TextAlign.center,
            style: theme.textTheme.bodyMedium?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );
  }
}

/// Labelled numbers side by side: the outcome of a tool at a glance.
class StatTiles extends StatelessWidget {
  const StatTiles({super.key, required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Wrap(spacing: 8, runSpacing: 12, children: children),
      ),
    );
  }
}

/// One number of [StatTiles], and whether it reads as bad news.
class StatTile extends StatelessWidget {
  const StatTile(this.label, this.value, {super.key, this.alarm = false});

  final String label;
  final String value;
  final bool alarm;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return SizedBox(
      width: 96,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            label,
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
          const SizedBox(height: 2),
          Text(
            value,
            style: theme.textTheme.titleMedium?.copyWith(
              color: alarm ? theme.colorScheme.error : null,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ],
      ),
    );
  }
}
