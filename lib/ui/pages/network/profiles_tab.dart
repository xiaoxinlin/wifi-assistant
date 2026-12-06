import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../../../core/network_controller.dart';
import '../../../src/rust/api/model.dart';

/// The networks the system remembers, with their keys and join QR codes.
class ProfilesTab extends StatelessWidget {
  const ProfilesTab({super.key, required this.network});

  final NetworkController network;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return ListenableBuilder(
      listenable: network,
      builder: (context, _) {
        final Widget body;
        if (!network.isLoaded) {
          body = const Center(child: CircularProgressIndicator());
        } else if (network.profilesError != null) {
          body = Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  network.profilesError!,
                  style: theme.textTheme.bodyLarge,
                  textAlign: TextAlign.center,
                ),
                const SizedBox(height: 12),
                OutlinedButton.icon(
                  onPressed: network.loadProfiles,
                  icon: const Icon(Icons.refresh),
                  label: const Text('重试'),
                ),
              ],
            ),
          );
        } else if (network.profiles.isEmpty) {
          body = Center(
            child: Text(
              // Some systems do not show an app this list at all.
              network.profilesNote ?? '没有已保存的网络',
              style: theme.textTheme.bodyLarge,
              textAlign: TextAlign.center,
            ),
          );
        } else {
          body = ListView(
            primary: false,
            padding: const EdgeInsets.all(16),
            children: [
              Align(
                alignment: Alignment.topCenter,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 760),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Card(
                        margin: EdgeInsets.zero,
                        clipBehavior: Clip.antiAlias,
                        child: Column(
                          children: [
                            for (final (i, p) in network.profiles.indexed) ...[
                              if (i > 0) const Divider(height: 1, indent: 72),
                              _ProfileTile(
                                key: ValueKey(p.ssid),
                                profile: p,
                                // Then a missing key is the system's doing,
                                // not the network's kind.
                                keysWithheld: network.profilesNote != null,
                              ),
                            ],
                          ],
                        ),
                      ),
                      const SizedBox(height: 8),
                      Text(
                        network.profilesNote ??
                            '密码只在本机显示，不会上传。二维码包含明文密码，请勿转发给不信任的人。',
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          );
        }
        return body;
      },
    );
  }
}

class _ProfileTile extends StatefulWidget {
  const _ProfileTile({
    super.key,
    required this.profile,
    required this.keysWithheld,
  });

  final SavedProfile profile;

  /// The platform does not hand out saved keys at all.
  final bool keysWithheld;

  @override
  State<_ProfileTile> createState() => _ProfileTileState();
}

class _ProfileTileState extends State<_ProfileTile> {
  bool _showKey = false;

  Future<void> _copy(String key) async {
    await Clipboard.setData(ClipboardData(text: key));
    if (!mounted) return;
    ScaffoldMessenger.of(context)
        .showSnackBar(const SnackBar(content: Text('密码已复制')));
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final p = widget.profile;
    final key = p.key;
    final subtitle = [p.auth, p.cipher, if (p.hidden) '隐藏网络'].join(' · ');
    return ExpansionTile(
      leading: Icon(p.open ? Icons.wifi : Icons.wifi_lock),
      title: Text(p.ssid),
      subtitle: Text(subtitle),
      childrenPadding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
      children: [
        if (key != null)
          Row(
            children: [
              Expanded(
                child: SelectableText(
                  _showKey ? key : '•' * key.length,
                  style: theme.textTheme.bodyLarge,
                ),
              ),
              IconButton(
                tooltip: _showKey ? '隐藏密码' : '显示密码',
                icon: Icon(_showKey ? Icons.visibility_off : Icons.visibility),
                onPressed: () => setState(() => _showKey = !_showKey),
              ),
              IconButton(
                tooltip: '复制密码',
                icon: const Icon(Icons.content_copy),
                onPressed: () => _copy(key),
              ),
            ],
          )
        else if (p.open)
          Text('开放网络，无需密码', style: theme.textTheme.bodyMedium)
        else if (widget.keysWithheld)
          Text('系统不向应用提供已保存网络的密码', style: theme.textTheme.bodyMedium)
        else
          Text('企业级（802.1X）网络没有可分享的密码', style: theme.textTheme.bodyMedium),
        if (p.qrPayload case final payload?) ...[
          const SizedBox(height: 12),
          Center(
            child: QrImageView(
              data: payload,
              size: 200,
              backgroundColor: scheme.surface,
            ),
          ),
          const SizedBox(height: 4),
          Text(
            '用手机相机扫码即可连接',
            textAlign: TextAlign.center,
            style: theme.textTheme.bodySmall?.copyWith(
              color: scheme.onSurfaceVariant,
            ),
          ),
        ],
      ],
    );
  }
}
