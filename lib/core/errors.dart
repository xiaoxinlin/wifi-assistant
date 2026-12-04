import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    show AnyhowException;

/// Text to show for an error thrown by the Rust core. `Result<_, String>`
/// failures cross the bridge as bare strings, stream failures as
/// [AnyhowException]; anything else is reported verbatim.
String describeError(Object error) => switch (error) {
  final String message => message,
  final AnyhowException error => error.message,
  _ => '$error',
};
