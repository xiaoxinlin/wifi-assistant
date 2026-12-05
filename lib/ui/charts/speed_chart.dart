import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import 'nice_scale.dart';

/// The speeds reported during a test, oldest first. The line breaks where
/// the download phase ends and the upload begins.
class SpeedChart extends StatelessWidget {
  const SpeedChart({super.key, required this.samples, required this.split});

  final List<double> samples;

  /// How many of the samples belong to the download.
  final int split;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SizedBox(
      height: 150,
      width: double.infinity,
      child: CustomPaint(
        painter: _SpeedPainter(
          samples: samples,
          split: split,
          grid: scheme.outlineVariant,
          label: scheme.onSurfaceVariant,
          download: scheme.primary,
          upload: scheme.tertiary,
        ),
      ),
    );
  }
}

class _SpeedPainter extends CustomPainter {
  const _SpeedPainter({
    required this.samples,
    required this.split,
    required this.grid,
    required this.label,
    required this.download,
    required this.upload,
  });

  final List<double> samples;
  final int split;
  final Color grid;
  final Color label;
  final Color download;
  final Color upload;

  static const _labelWidth = 52.0;
  static const _top = 14.0;
  static const _bottomHeight = 16.0;

  @override
  void paint(Canvas canvas, Size size) {
    final plot = Rect.fromLTWH(
      _labelWidth,
      _top,
      math.max(0, size.width - _labelWidth),
      math.max(0, size.height - _top - _bottomHeight),
    );
    final top = niceCeil(
      samples.fold<double>(0, (highest, mbps) => math.max(highest, mbps)),
    );
    final gridPaint = Paint()
      ..color = grid
      ..strokeWidth = 1;
    for (final share in const [0.0, 0.5, 1.0]) {
      final y = plot.bottom - plot.height * share;
      canvas.drawLine(Offset(plot.left, y), Offset(plot.right, y), gridPaint);
      _text(canvas, '${(top * share).round()}', Offset(0, y - 7));
    }
    _text(canvas, 'Mbit/s', Offset(0, plot.bottom + 4));

    if (samples.length < 2) return;
    Offset point(int i) => Offset(
      plot.left + plot.width * i / (samples.length - 1),
      plot.bottom - plot.height * samples[i] / top,
    );
    // One segment per phase, each filled down to the axis.
    for (final (from, to, color) in [
      (0, math.max(1, split), download),
      (math.min(split, samples.length - 1), samples.length, upload),
    ]) {
      if (to - from < 2) continue;
      final first = point(from);
      final last = point(to - 1);
      final line = Path()..moveTo(first.dx, first.dy);
      for (var i = from + 1; i < to; i++) {
        line.lineTo(point(i).dx, point(i).dy);
      }
      final area = Path.from(line)
        ..lineTo(last.dx, plot.bottom)
        ..lineTo(first.dx, plot.bottom)
        ..close();
      canvas.drawPath(area, Paint()..color = color.withValues(alpha: 0.14));
      canvas.drawPath(
        line,
        Paint()
          ..color = color
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2
          ..strokeJoin = StrokeJoin.round,
      );
      canvas.drawCircle(last, 3.5, Paint()..color = color);
    }
  }

  void _text(Canvas canvas, String text, Offset at) =>
      TextPainter(
          text: TextSpan(
            text: text,
            style: TextStyle(color: label, fontSize: 11),
          ),
          textDirection: TextDirection.ltr,
        )
        ..layout()
        ..paint(canvas, at);

  @override
  bool shouldRepaint(_SpeedPainter old) =>
      !identical(old.samples, samples) ||
      old.split != split ||
      old.download != download;
}
