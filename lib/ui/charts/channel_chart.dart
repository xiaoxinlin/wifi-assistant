import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../src/rust/api/model.dart';

/// How crowded each channel of one band is, as a row of bars.
class ChannelChart extends StatelessWidget {
  const ChannelChart({super.key, required this.plan, this.currentChannel});

  final ChannelPlan plan;

  /// Channel the adapter is on, when it is in this band.
  final int? currentChannel;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SizedBox(
      height: 128,
      width: double.infinity,
      child: CustomPaint(
        painter: _ChannelPainter(
          plan: plan,
          currentChannel: currentChannel,
          bar: scheme.primary,
          recommended: scheme.tertiary,
          idle: scheme.surfaceContainerHighest,
          label: scheme.onSurfaceVariant,
        ),
      ),
    );
  }
}

class _ChannelPainter extends CustomPainter {
  const _ChannelPainter({
    required this.plan,
    required this.currentChannel,
    required this.bar,
    required this.recommended,
    required this.idle,
    required this.label,
  });

  final ChannelPlan plan;
  final int? currentChannel;
  final Color bar;
  final Color recommended;
  final Color idle;
  final Color label;

  static const _top = 6.0;
  static const _bottom = 18.0;

  @override
  void paint(Canvas canvas, Size size) {
    final loads = plan.loads;
    if (loads.isEmpty) return;
    final plot = Rect.fromLTWH(
      0,
      _top,
      size.width,
      math.max(0, size.height - _top - _bottom),
    );
    final slot = plot.width / loads.length;
    final barWidth = math.max(1.0, slot - 2);
    // Three-digit labels do not fit under narrow bars: skip every other one.
    final step = slot < 26 ? 2 : 1;
    final radius = Radius.circular(math.min(3, barWidth / 2));
    for (final (i, load) in loads.indexed) {
      final x = plot.left + i * slot;
      final height = math.max(plot.height * load.load / 100, 2.0);
      final color = switch (load.channel) {
        _ when load.channel == currentChannel => bar,
        _ when load.channel == plan.recommended => recommended,
        _ => idle,
      };
      canvas.drawRRect(
        RRect.fromRectAndCorners(
          Rect.fromLTWH(x + 1, plot.bottom - height, barWidth, height),
          topLeft: radius,
          topRight: radius,
        ),
        Paint()..color = color,
      );
      if (i % step == 0) {
        final caption = '${load.channel}';
        final painter = TextPainter(
          text: TextSpan(
            text: caption,
            style: TextStyle(color: label, fontSize: 10),
          ),
          textDirection: TextDirection.ltr,
        )..layout();
        painter.paint(
          canvas,
          Offset(x + (slot - painter.width) / 2, plot.bottom + 4),
        );
      }
    }
  }

  @override
  bool shouldRepaint(_ChannelPainter old) =>
      old.plan != plan || old.currentChannel != currentChannel;
}
