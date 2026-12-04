import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core/devices_controller.dart';
import '../../core/network_controller.dart';
import '../../core/runtime.dart';
import 'devices_page.dart';
import 'network_page.dart';
import 'placeholder_page.dart';
import 'settings_page.dart';

class _Destination {
  const _Destination({required this.icon, required this.label});

  final IconData icon;
  final String label;
}

const _destinations = [
  _Destination(icon: Icons.devices_outlined, label: '设备'),
  _Destination(icon: Icons.wifi_outlined, label: '网络'),
  _Destination(icon: Icons.handyman_outlined, label: '工具'),
  _Destination(icon: Icons.settings_outlined, label: '设置'),
];

/// Adaptive navigation chrome around the four top-level pages.
///
/// The pages live in an [IndexedStack] so each keeps its state (and its live
/// streams) while another tab is shown. Widths of 840+ get a side rail.
///
/// The shell owns the [DevicesController] and the [NetworkController]: the
/// first LAN sweep starts by itself as soon as the Rust core is up, and the
/// Wi-Fi signal is recorded only while the Network tab is on screen.
class HomeShell extends StatefulWidget {
  const HomeShell({super.key, required this.runtime});

  final AppRuntime runtime;

  @override
  State<HomeShell> createState() => _HomeShellState();
}

class _HomeShellState extends State<HomeShell> {
  final _devices = DevicesController();
  final _network = NetworkController();
  bool _started = false;
  int _index = 0;

  static const _networkTab = 1;

  void _select(int index) {
    setState(() => _index = index);
    if (index == _networkTab) {
      unawaited(_network.startSampling());
    } else if (_network.isSampling) {
      unawaited(_network.stopSampling());
    }
  }

  @override
  void initState() {
    super.initState();
    widget.runtime.addListener(_onRuntime);
    _onRuntime();
  }

  @override
  void didUpdateWidget(covariant HomeShell oldWidget) {
    super.didUpdateWidget(oldWidget);
    oldWidget.runtime.removeListener(_onRuntime);
    widget.runtime.addListener(_onRuntime);
    _onRuntime();
  }

  void _onRuntime() {
    if (!widget.runtime.isReady || _started) return;
    _started = true;
    unawaited(_start());
  }

  Future<void> _start() async {
    unawaited(_network.load());
    try {
      await _devices.load();
    } catch (_) {
      // The first sweep reports why the network is unusable.
    }
    if (mounted) await _devices.scan();
  }

  @override
  void dispose() {
    widget.runtime.removeListener(_onRuntime);
    _devices.dispose();
    _network.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final pages = [
      DevicesPage(runtime: widget.runtime, devices: _devices),
      NetworkPage(network: _network),
      const PlaceholderPage(title: '工具', subtitle: 'Ping、路由追踪、端口扫描、DNS、测速、诊断'),
      SettingsPage(runtime: widget.runtime),
    ];
    return LayoutBuilder(
      builder: (context, constraints) {
        final wide = constraints.maxWidth >= 840;
        final body = IndexedStack(index: _index, children: pages);
        if (wide) {
          return Scaffold(
            body: Row(
              children: [
                SafeArea(
                  child: NavigationRail(
                    selectedIndex: _index,
                    onDestinationSelected: _select,
                    labelType: NavigationRailLabelType.all,
                    destinations: [
                      for (final d in _destinations)
                        NavigationRailDestination(
                          icon: Icon(d.icon),
                          label: Text(d.label),
                        ),
                    ],
                  ),
                ),
                const VerticalDivider(width: 1),
                Expanded(child: body),
              ],
            ),
          );
        }
        return Scaffold(
          body: body,
          bottomNavigationBar: NavigationBar(
            selectedIndex: _index,
            onDestinationSelected: _select,
            destinations: [
              for (final d in _destinations)
                NavigationDestination(icon: Icon(d.icon), label: d.label),
            ],
          ),
        );
      },
    );
  }
}
