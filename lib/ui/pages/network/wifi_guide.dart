import 'package:material_ui/material_ui.dart';

import '../../../core/host_controller.dart';
import '../../../platform/host_bridge.dart';
import '../../../platform/wifi_source.dart';

/// The way out of a Wi-Fi fact the platform would not tell, for the matters
/// the user can clear: a permission to grant, a switch to turn on.
class WifiFix extends StatelessWidget {
  const WifiFix({
    super.key,
    required this.problem,
    required this.host,
    required this.onDone,
    this.compact = false,
  });

  /// What stands in the way.
  final WifiUnavailable problem;
  final HostController host;

  /// Runs once the user is back from the system's dialog or page.
  final Future<void> Function() onDone;

  /// A small button, to sit under an error message.
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final (label, icon) = switch (problem.code) {
      WifiUnavailable.permission => ('授予定位权限', Icons.location_on_outlined),
      WifiUnavailable.locationOff => ('打开定位设置', Icons.location_on_outlined),
      WifiUnavailable.off => ('打开 Wi-Fi 设置', Icons.wifi),
      _ => ('', Icons.settings_outlined),
    };
    if (compact) {
      return TextButton.icon(
        onPressed: _act,
        icon: Icon(icon, size: 18),
        label: Text(label),
      );
    }
    return FilledButton.tonalIcon(
      onPressed: _act,
      icon: Icon(icon),
      label: Text(label),
    );
  }

  Future<void> _act() async {
    switch (problem.code) {
      case WifiUnavailable.permission:
        final permissions = await host.requestPermissions();
        // "Don't ask again" leaves the app's page in the settings as the
        // only way to change it.
        if (!Permissions.canAsk(permissions.location)) {
          await host.openAppSettings();
        }
      case WifiUnavailable.locationOff:
        await host.openLocationSettings();
      case WifiUnavailable.off:
        await host.openWifiSettings();
    }
    await onDone();
  }
}
