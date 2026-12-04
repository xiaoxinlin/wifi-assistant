import 'package:material_ui/material_ui.dart';

import '../../core/runtime.dart';

/// Settings tab. For now it only shows the version and what the running
/// platform lets the core do; monitor options and data management follow.
class SettingsPage extends StatelessWidget {
  const SettingsPage({super.key, required this.runtime});

  final AppRuntime runtime;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('设置')),
      body: ListenableBuilder(
        listenable: runtime,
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
            child: ListView(
              padding: const EdgeInsets.all(16),
              children: [
                Card(
                  child: Column(
                    children: [
                      for (final (i, row) in rows.indexed) ...[
                        if (i > 0) const Divider(height: 1),
                        ListTile(title: Text(row.$1), trailing: Text(row.$2)),
                      ],
                    ],
                  ),
                ),
                const SizedBox(height: 16),
                const Text('巡检、提醒与数据管理在后续版本实现。'),
              ],
            ),
          );
        },
      ),
    );
  }
}
