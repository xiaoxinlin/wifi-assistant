import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'core/runtime.dart';
import 'ui/app.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final runtime = AppRuntime();
  // Do not block the first frame on the Rust core: the shell renders at once
  // and each page waits on the runtime state it needs.
  unawaited(runtime.start());
  runApp(WifiAssistantApp(runtime: runtime));
}
