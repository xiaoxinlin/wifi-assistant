import 'package:flutter/services.dart'
    show MissingPluginException, PlatformException;
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;

import '../platform/wifi_source.dart';

/// Text to show for an error thrown by the Rust core. `Result<_, String>`
/// failures cross the bridge as bare strings, stream failures as
/// [AnyhowException]; a platform layer's refusal as [WifiUnavailable];
/// anything else is reported verbatim.
String describeError(Object error) => switch (error) {
  final String message => message,
  final AnyhowException error => error.message,
  final WifiUnavailable problem => problem.message,
  final PlatformException problem =>
    problem.message ?? '系统没有回应（${problem.code}）',
  final MissingPluginException _ => '这个平台没有这项功能',
  _ => '$error',
};
