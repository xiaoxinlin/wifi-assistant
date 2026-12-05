import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import 'nice_scale.dart';

/// One bar per ping reply: its round-trip time, or a red cross where no
/// reply came.
class RttChart extends StatelessWidget {
  const RttChart({super.key, required this.times});

  final List<int?> times;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SizedBox(
      height: 132,
      width: double.infinity,
      child: CustomPaint(
        painter: _RttPainter(
          times: times,
          bar: scheme.primary,
          missed: scheme.error,
          grid: scheme.outlineVariant,
          label: scheme.onSurfaceVariant,
        ),
      ),
    );
  }
}

class _RttPainter extends CustomPainter {
  const _RttPainter({
    required this.times,
    required this.bar,
    required this.missed,
    required this.grid,
    required this.label,
  });

  final List<int?> times;
  final Color bar;
  final Color missed;
  final Color grid;
  final Color label;

  static const _labelWidth = 56.0;
  static const _top = 14.0;
  static const _bottomHeight = 8.0;

  @override
  void paint(Canvas canvas, Size size) {
    final plot = Rect.fromLTWH(
      _labelWidth,
      _top,
      math.max(0, size.width - _labelWidth),
      math.max(0, size.height - _top - _bottomHeight),
    );
    final top = niceCeil(times.nonNulls.fold<int>(0, math.max));
    final gridPaint = Paint()
      ..color = grid
      ..strokeWidth = 1;
    // The unit travels with the top value, so the axis needs no caption.
    String axis(num value) => value == value.roundToDouble()
        ? '${value.toInt()}'
        : value.toStringAsFixed(1);
    for (final share in const [1.0, 0.5, 0.0]) {
      final y = plot.bottom - plot.height * share;
      canvas.drawLine(Offset(plot.left, y), Offset(plot.right, y), gridPaint);
      final value = axis(top * share);
      _text(canvas, share == 1.0 ? '$value ms' : value, Offset(0, y - 7));
    }

    if (times.isEmpty) return;
    final slot = plot.width / times.length;
    final width = math.min(slot * 0.6, 28.0);
    for (final (i, time) in times.indexed) {
      final x = plot.left + slot * i + (slot - width) / 2;
      final middle = x + width / 2;
      if (time case final time?) {
        final height = math.max(3.0, plot.height * time / top);
        canvas.drawRRect(
          RRect.fromRectAndRadius(
            Rect.fromLTWH(x, plot.bottom - height, width, height),
            const Radius.circular(3),
          ),
          Paint()..color = bar,
        );
        // The value above the bar when there is room for it.
        if (slot >= 26) {
          final value = time == 0 ? '<1' : '$time';
          _text(
            canvas,
            value,
            Offset(middle - _width(value) / 2, plot.bottom - height - 14),
          );
        }
      } else {
        // A cross where the bar would have stood.
        final center = Offset(middle, plot.bottom - plot.height / 2);
        final arm = math.min(5.0, width / 2);
        final cross = Paint()
          ..color = missed
          ..strokeWidth = 2
          ..strokeCap = StrokeCap.round;
        canvas.drawLine(
          center - Offset(arm, arm),
          center + Offset(arm, arm),
          cross,
        );
        canvas.drawLine(
          center + Offset(-arm, arm),
          center + Offset(arm, -arm),
          cross,
        );
      }
    }
  }

  double _width(String text) => _painter(text).width;

  void _text(Canvas canvas, String text, Offset at) =>
      _painter(text).paint(canvas, at);

  TextPainter _painter(String text) => TextPainter(
    text: TextSpan(
      text: text,
      style: TextStyle(color: label, fontSize: 11),
    ),
    textDirection: TextDirection.ltr,
  )..layout();

  @override
  bool shouldRepaint(_RttPainter old) =>
      !identical(old.times, times) || old.bar != bar || old.missed != missed;
}
