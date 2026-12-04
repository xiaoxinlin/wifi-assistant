import 'package:material_ui/material_ui.dart';
import 'package:flutter_localizations/flutter_localizations.dart'
    show GlobalWidgetsLocalizations;

import '../core/runtime.dart';
import 'pages/home_shell.dart';

/// Root widget: theme, localizations and the four-tab shell.
class WifiAssistantApp extends StatelessWidget {
  const WifiAssistantApp({super.key, required this.runtime});

  final AppRuntime runtime;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'WiFi 助手',
      debugShowCheckedModeBanner: false,
      theme: _theme(Brightness.light),
      darkTheme: _theme(Brightness.dark),
      // Every declared locale must be covered by the delegates, otherwise a
      // device set to an uncovered language crashes the whole render tree.
      localizationsDelegates: const [
        GlobalMaterialLocalizations.delegate,
        GlobalWidgetsLocalizations.delegate,
      ],
      supportedLocales: const [Locale('zh'), Locale('en')],
      home: HomeShell(runtime: runtime),
    );
  }

  ThemeData _theme(Brightness brightness) {
    final scheme = ColorScheme.fromSeed(
      seedColor: const Color(0xFF3D6DEB),
      brightness: brightness,
    );
    return ThemeData(colorScheme: scheme, useMaterial3: true);
  }
}
