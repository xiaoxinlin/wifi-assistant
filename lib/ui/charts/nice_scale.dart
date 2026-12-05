import 'dart:math' as math;

/// The smallest round number (1, 2, 2.5 or 5 times a power of ten) that is at
/// least `value`, and never less than 1: what a chart's top grid line sits
/// at.
int niceCeil(num value) {
  final target = math.max(1, value.toDouble());
  final magnitude = math
      .pow(10, (math.log(target) / math.ln10).floor())
      .toDouble();
  for (final step in const [1, 2, 2.5, 5, 10]) {
    final candidate = step * magnitude;
    if (candidate >= target) return candidate.round();
  }
  return (10 * magnitude).round();
}
