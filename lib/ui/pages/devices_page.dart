import 'package:material_ui/material_ui.dart';

import '../../core/runtime.dart';
import '../../src/rust/api.dart';

/// Devices tab. For now it only proves the Rust link end to end; the scan
/// list and detail view replace this in the next milestone.
class DevicesPage extends StatelessWidget {
  const DevicesPage({super.key, required this.runtime});

  final AppRuntime runtime;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('设备')),
      body: ListenableBuilder(
        listenable: runtime,
        builder: (context, _) => switch (runtime.state) {
          BootstrapState.loading => const Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                CircularProgressIndicator(),
                SizedBox(height: 16),
                Text('正在启动 Rust 核心…'),
              ],
            ),
          ),
          BootstrapState.failed => _FailureView(
            message: runtime.error ?? '未知错误',
            onRetry: runtime.start,
          ),
          BootstrapState.ready => _ReadyView(
            version: runtime.coreVersion,
            caps: runtime.caps!,
          ),
        },
      ),
    );
  }
}

class _FailureView extends StatelessWidget {
  const _FailureView({required this.message, required this.onRetry});

  final String message;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 560),
        child: Card(
          color: theme.colorScheme.errorContainer,
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('Rust 核心启动失败', style: theme.textTheme.titleMedium),
                const SizedBox(height: 8),
                SelectableText(message),
                const SizedBox(height: 16),
                FilledButton.tonal(
                  onPressed: onRetry,
                  child: const Text('重试'),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _ReadyView extends StatelessWidget {
  const _ReadyView({required this.version, required this.caps});

  final String version;
  final PlatformCaps caps;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final rows = [
      ('系统', caps.os),
      ('原生 WiFi 接口', caps.wifiNative ? '可用' : '由平台层提供'),
      ('自建 ICMP', caps.rawIcmp ? '可用' : '借用系统 ping'),
      ('读取已保存网络', caps.savedProfiles ? '可用' : '不可用'),
      ('系统托盘', caps.tray ? '可用' : '不可用'),
    ];
    return SafeArea(
      bottom: false,
      child: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Rust 核心已就绪', style: theme.textTheme.titleMedium),
                  const SizedBox(height: 4),
                  Text(version),
                ],
              ),
            ),
          ),
          const SizedBox(height: 16),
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
        ],
      ),
    );
  }
}
