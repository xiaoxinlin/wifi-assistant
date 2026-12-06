import 'package:material_ui/material_ui.dart';

import '../../core/host_controller.dart';
import '../../core/runtime.dart';
import '../../core/watch_controller.dart';
import '../../platform/host_bridge.dart';
import '../watch_format.dart';
import 'tools/tool_panel.dart' show PickField;

/// Settings tab: the background watch, the tray, what Android asks of the
/// user, and what the running platform lets the core do.
class SettingsPage extends StatelessWidget {
  const SettingsPage({
    super.key,
    required this.runtime,
    required this.watch,
    required this.host,
  });

  final AppRuntime runtime;
  final WatchController watch;
  final HostController host;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('设置')),
      body: ListenableBuilder(
        listenable: Listenable.merge([runtime, watch, host]),
        builder: (context, _) {
          final caps = runtime.caps;
          final rows = [
            ('核心版本', runtime.coreVersion),
            ('系统', caps?.os ?? '-'),
            ('原生 WiFi 接口', caps?.wifiNative == true ? '可用' : '由平台层提供'),
            ('自建 ICMP', caps?.rawIcmp == true ? '可用' : '借用系统 ping'),
            ('读取已保存网络', caps?.savedProfiles == true ? '可用' : '不可用'),
            ('系统托盘', caps?.tray == true ? '可用' : '不可用'),
          ];
          return SafeArea(
            bottom: false,
            child: Align(
              alignment: Alignment.topCenter,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 720),
                child: ListView(
                  padding: const EdgeInsets.all(16),
                  children: [
                    _watchCard(context),
                    if (caps?.tray == true) ...[
                      const SizedBox(height: 16),
                      _trayCard(context),
                    ],
                    if (host.isAndroid) ...[
                      const SizedBox(height: 16),
                      _AndroidCard(host: host),
                    ],
                    const SizedBox(height: 16),
                    Card(
                      child: Column(
                        children: [
                          for (final (i, row) in rows.indexed) ...[
                            if (i > 0) const Divider(height: 1),
                            ListTile(
                              title: Text(row.$1),
                              trailing: Text(row.$2),
                            ),
                          ],
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          );
        },
      ),
    );
  }

  Widget _watchCard(BuildContext context) {
    final theme = Theme.of(context);
    final settings = watch.settings;
    final status =
        watch.error ??
        watchStatus(
          settings,
          sweeps: watch.sweeps,
          online: watch.online,
          lastSweepAt: watch.lastSweepAt,
        );
    return Card(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SwitchListTile(
            title: const Text('后台巡检'),
            subtitle: const Text('定时扫描局域网，记录设备的出现与离开'),
            value: settings.enabled,
            // The stored settings are not in yet; leave the switch alone.
            onChanged: watch.isLoaded
                ? (value) => watch.update((s) => s.copyWith(enabled: value))
                : null,
          ),
          if (settings.enabled) ...[
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: PickField<int>(
                label: '巡检间隔',
                value: settings.intervalSecs.toInt(),
                items: intervalItems(settings.intervalSecs.toInt()),
                onPicked: (seconds) =>
                    watch.update((s) => s.copyWith(intervalSecs: seconds)),
              ),
            ),
            SwitchListTile(
              title: const Text('发现新设备时提醒'),
              subtitle: const Text('第一次在局域网里看到它'),
              value: settings.notifyNew,
              onChanged: (value) =>
                  watch.update((s) => s.copyWith(notifyNew: value)),
            ),
            SwitchListTile(
              title: const Text('设备上线、离线时提醒'),
              value: settings.notifyState,
              onChanged: (value) =>
                  watch.update((s) => s.copyWith(notifyState: value)),
            ),
          ],
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
            child: Row(
              children: [
                if (watch.isRunning) ...[
                  const SizedBox(
                    width: 12,
                    height: 12,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  ),
                  const SizedBox(width: 10),
                ],
                Expanded(
                  child: Text(
                    status,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: watch.error != null
                          ? theme.colorScheme.error
                          : theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ),
                if (watch.error != null && settings.enabled)
                  TextButton(onPressed: watch.start, child: const Text('重试')),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _trayCard(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final error = host.error;
    final ready = host.hasTray;
    return Card(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // Not a switch of its own: the icon is what makes "close = hide"
          // possible, and it is either there or it is not.
          ListTile(
            leading: Icon(
              ready ? Icons.check_circle_outline : Icons.error_outline,
              color: ready ? scheme.primary : scheme.error,
            ),
            title: const Text('关闭窗口时收进托盘'),
            subtitle: Text(
              ready ? '托盘图标已在通知区。程序在后台继续巡检，提醒以气泡显示' : '托盘图标没有创建成功，关闭窗口即退出',
            ),
          ),
          if (error != null)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text(
                error,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.error,
                ),
              ),
            ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
            child: Wrap(
              spacing: 8,
              children: [
                OutlinedButton.icon(
                  onPressed: host.hasTray ? host.hide : null,
                  icon: const Icon(Icons.vertical_align_bottom, size: 18),
                  label: const Text('收进托盘'),
                ),
                OutlinedButton.icon(
                  style: OutlinedButton.styleFrom(
                    foregroundColor: theme.colorScheme.error,
                  ),
                  onPressed: host.quit,
                  icon: const Icon(Icons.power_settings_new, size: 18),
                  label: const Text('退出程序'),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// What Android asks of the user: the permissions the Wi-Fi facts need, the
/// notifications the watch speaks through, and not dozing off while it runs.
class _AndroidCard extends StatefulWidget {
  const _AndroidCard({required this.host});

  final HostController host;

  @override
  State<_AndroidCard> createState() => _AndroidCardState();
}

class _AndroidCardState extends State<_AndroidCard>
    with WidgetsBindingObserver {
  Permissions? _permissions;
  bool? _unrestricted;

  /// True while a button's work is under way.
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _load();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // Back from a page of the settings the user was sent to.
    if (state == AppLifecycleState.resumed) _load();
  }

  Future<void> _load() async {
    try {
      final permissions = await widget.host.permissions();
      final unrestricted = await widget.host.isIgnoringBatteryOptimizations();
      if (!mounted) return;
      setState(() {
        _permissions = permissions;
        _unrestricted = unrestricted;
      });
    } catch (_) {
      // Asked again on the next build, or when the user comes back.
    }
  }

  /// Does what the button says, then reads the state over: the answer may
  /// have changed more than the one thing asked for.
  Future<void> _act(Future<Object?> Function() away) async {
    setState(() => _busy = true);
    try {
      await away();
    } catch (_) {
      // The system refused to open what was asked for; nothing to undo.
    }
    _busy = false;
    await _load();
  }

  /// The way to a permission that is not granted: asking, or the app's page
  /// in the settings once the system stopped asking.
  Widget? _wayTo(PermissionState? state) {
    if (state == null || state == PermissionState.granted) return null;
    final ask = Permissions.canAsk(state);
    return TextButton(
      onPressed: _busy
          ? null
          : () => _act(
              // Either ask, or go to the app's page in the settings.
              ask
                  ? widget.host.requestPermissions
                  : widget.host.openAppSettings,
            ),
      child: Text(ask ? '允许' : '打开设置'),
    );
  }

  Widget _line(
    BuildContext context, {
    required bool? granted,
    required String title,
    required String subtitle,
    Widget? trailing,
  }) {
    final scheme = Theme.of(context).colorScheme;
    return ListTile(
      leading: Icon(switch (granted) {
        true => Icons.check_circle_outline,
        false => Icons.error_outline,
        null => Icons.help_outline,
      }, color: granted == false ? scheme.error : scheme.primary),
      title: Text(title),
      subtitle: Text(subtitle),
      trailing: trailing,
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final permissions = _permissions;
    final unrestricted = _unrestricted;
    return Card(
      child: Column(
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    '安卓权限与后台',
                    style: theme.textTheme.titleSmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ),
              ],
            ),
          ),
          _line(
            context,
            granted: permissions?.location == PermissionState.granted,
            title: '定位权限',
            subtitle: '安卓只向有定位权限的应用提供 WiFi 信息；定位开关也要打开',
            trailing: _wayTo(permissions?.location),
          ),
          _line(
            context,
            granted: permissions?.notifications == PermissionState.granted,
            title: '通知',
            subtitle: '巡检发现的变化在后台以通知告知',
            trailing: _wayTo(permissions?.notifications),
          ),
          _line(
            context,
            granted: unrestricted,
            title: '后台运行',
            subtitle: '不受电池优化限制时，熄屏后巡检也不会停下',
            trailing: unrestricted == false
                ? TextButton(
                    onPressed: _busy
                        ? null
                        : () => _act(
                            widget.host.requestIgnoreBatteryOptimizations,
                          ),
                    child: const Text('取消优化'),
                  )
                : null,
          ),
          const SizedBox(height: 8),
        ],
      ),
    );
  }
}
