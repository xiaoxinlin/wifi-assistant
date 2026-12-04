import 'package:material_ui/material_ui.dart';

import '../../core/runtime.dart';
import 'devices_page.dart';
import 'placeholder_page.dart';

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
class HomeShell extends StatefulWidget {
  const HomeShell({super.key, required this.runtime});

  final AppRuntime runtime;

  @override
  State<HomeShell> createState() => _HomeShellState();
}

class _HomeShellState extends State<HomeShell> {
  int _index = 0;

  void _select(int index) => setState(() => _index = index);

  @override
  Widget build(BuildContext context) {
    final pages = [
      DevicesPage(runtime: widget.runtime),
      const PlaceholderPage(title: '网络', subtitle: '当前 WiFi 详情、信道分析、已保存网络'),
      const PlaceholderPage(title: '工具', subtitle: 'Ping、路由追踪、端口扫描、DNS、测速、诊断'),
      const PlaceholderPage(title: '设置', subtitle: '巡检、提醒、数据与关于'),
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
