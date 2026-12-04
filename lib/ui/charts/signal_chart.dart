import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../src/rust/api/model.dart';

/// The signal of the current connection over the last few minutes.
class SignalChart extends StatelessWidget {
  const SignalChart({super.key, required this.samples});

  final List<SignalSample> samples;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SizedBox(
      height: 190,
      width: double.infinity,
      child: CustomPaint(
        painter: _SignalPainter(
          samples: samples,
          grid: scheme.outlineVariant,
          label: scheme.onSurfaceVariant,
          line: scheme.primary,
          weak: scheme.error,
        ),
      ),
    );
  }
}

class _SignalPainter extends CustomPainter {
  const _SignalPainter({
    required this.samples,
    required this.grid,
    required this.label,
    required this.line,
    required this.weak,
  });

  final List<SignalSample> samples;
  final Color grid;
  final Color label;
  final Color line;
  final Color weak;

  static const _labelWidth = 46.0;
  static const _bottomHeight = 20.0;

  /// The curve shows at least this many seconds, so it does not start
  /// squeezed against the right edge.
  static const _minWindowMs = 60_000;

  @override
  void paint(Canvas canvas, Size size) {
    final plot = Rect.fromLTWH(
      _labelWidth,
      0,
      math.max(0, size.width - _labelWidth),
      math.max(0, size.height - _bottomHeight),
    );
    final gridPaint = Paint()
      ..color = grid
      ..strokeWidth = 1;
    for (var quality = 0; quality <= 100; quality += 25) {
      final y = plot.bottom - plot.height * quality / 100;
      canvas.drawLine(Offset(plot.left, y), Offset(plot.right, y), gridPaint);
      _text(canvas, '${quality ~/ 2 - 100}', Offset(0, y - 7));
    }
    _text(canvas, 'dBm', const Offset(0, 8));

    if (samples.isEmpty) return;
    final first = samples.first.atMs.toInt();
    final last = samples.last.atMs.toInt();
    final start = math.min(first, last - _minWindowMs);
    final span = math.max(1, last - start);
    Offset? point(SignalSample s) {
      final at = s.atMs.toInt();
      if (!s.connected || at < start) return null;
      return Offset(
        plot.left + plot.width * (at - start) / span,
        plot.bottom - plot.height * s.signal / 100,
      );
    }

    // The curve breaks wherever the connection dropped.
    final area = Path();
    final curve = Path();
    Offset? previous;
    void closeSegment() {
      final last = previous;
      if (last == null) return;
      area
        ..lineTo(last.dx, plot.bottom)
        ..close();
      previous = null;
    }

    for (final s in samples) {
      final p = point(s);
      if (p == null) {
        closeSegment();
        continue;
      }
      if (previous == null) {
        curve.moveTo(p.dx, p.dy);
        area
          ..moveTo(p.dx, plot.bottom)
          ..lineTo(p.dx, p.dy);
      } else {
        curve.lineTo(p.dx, p.dy);
        area.lineTo(p.dx, p.dy);
      }
      previous = p;
    }
    closeSegment();

    canvas.drawPath(area, Paint()..color = line.withValues(alpha: 0.15));
    canvas.drawPath(
      curve,
      Paint()
        ..color = line
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
    // Weak readings are marked.
    final dot = Paint()..color = weak;
    for (final s in samples) {
      final p = s.signal < 35 ? point(s) : null;
      if (p != null) canvas.drawCircle(p, 2.5, dot);
    }
    final head = samples.reversed.map(point).nonNulls.firstOrNull;
    if (head != null) canvas.drawCircle(head, 4, Paint()..color = line);

    final window = Duration(milliseconds: span);
    final caption = window.inMinutes > 0
        ? '最近 ${window.inMinutes} 分钟'
        : '最近 ${window.inSeconds} 秒';
    _text(
      canvas,
      caption,
      Offset(plot.right - _width(caption), plot.bottom + 4),
    );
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
  bool shouldRepaint(_SignalPainter old) => !identical(old.samples, samples);
}
