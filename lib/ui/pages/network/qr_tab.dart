import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../../../core/errors.dart';
import '../../../core/qr_controller.dart';
import '../../../src/rust/api/model.dart';
import '../../widgets/error_banner.dart';
import '../../wifi_format.dart';

/// Join QR codes: reading them off a picture or the clipboard, and making
/// one for a network.
class QrTab extends StatelessWidget {
  const QrTab({
    super.key,
    required this.qr,
    this.canJoin = false,
    this.canReadClipboard = true,
  });

  final QrController qr;

  /// Whether this device joins a network by itself.
  final bool canJoin;

  /// Whether a screenshot on the clipboard can be read; only Windows keeps
  /// one an app may see.
  final bool canReadClipboard;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: qr,
      builder: (context, _) => ListView(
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
                  _ReaderCard(
                    qr: qr,
                    canJoin: canJoin,
                    canReadClipboard: canReadClipboard,
                  ),
                  const SizedBox(height: 12),
                  _Maker(qr: qr),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// Copies [text] and says so.
Future<void> _copy(BuildContext context, String text, String done) async {
  await Clipboard.setData(ClipboardData(text: text));
  if (!context.mounted) return;
  ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(done)));
}

/// What was read, and a way to read more.
class _ReaderCard extends StatelessWidget {
  const _ReaderCard({
    required this.qr,
    required this.canJoin,
    required this.canReadClipboard,
  });

  final QrController qr;
  final bool canJoin;
  final bool canReadClipboard;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final muted = theme.textTheme.bodyMedium?.copyWith(
      color: scheme.onSurfaceVariant,
    );
    final busy = qr.isReading;
    final readings = qr.readings;
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              '扫码联网',
              style: theme.textTheme.titleSmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 4),
            Text(
              canReadClipboard
                  ? '选一张带二维码的图片，或直接读剪贴板里的截图。认出 WiFi 二维码后可以连接。'
                  : '选一张带二维码的图片。认出 WiFi 二维码后可以连接。',
              style: muted,
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                OutlinedButton.icon(
                  onPressed: busy ? null : qr.readPicture,
                  icon: const Icon(Icons.image_outlined, size: 18),
                  label: const Text('选择图片'),
                ),
                if (canReadClipboard)
                  OutlinedButton.icon(
                    onPressed: busy ? null : qr.readClipboard,
                    icon: const Icon(Icons.content_paste, size: 18),
                    label: const Text('读取剪贴板'),
                  ),
              ],
            ),
            if (busy) ...[
              const SizedBox(height: 12),
              const LinearProgressIndicator(),
              const SizedBox(height: 8),
              Text(
                '正在识别…',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
            if (qr.readError case final message?) ...[
              const SizedBox(height: 12),
              ErrorBanner(message),
            ],
            for (final (i, reading) in readings.indexed) ...[
              const SizedBox(height: 12),
              if (i > 0) ...[
                const Divider(height: 24),
                const SizedBox(height: 4),
              ],
              if (reading.wifi case final wifi?)
                _WifiCode(
                  key: ValueKey(reading.payload),
                  wifi: wifi,
                  qr: qr,
                  canJoin: canJoin,
                )
              else
                _OtherCode(payload: reading.payload),
            ],
          ],
        ),
      ),
    );
  }
}

/// A `WIFI:` code: the network, its key, and the way onto it.
class _WifiCode extends StatefulWidget {
  const _WifiCode({
    super.key,
    required this.wifi,
    required this.qr,
    required this.canJoin,
  });

  final WifiQr wifi;
  final QrController qr;
  final bool canJoin;

  @override
  State<_WifiCode> createState() => _WifiCodeState();
}

class _WifiCodeState extends State<_WifiCode> {
  bool _showKey = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final qr = widget.qr;
    final wifi = widget.wifi;
    final open = wifi.password.isEmpty || wifi.auth.toLowerCase() == 'nopass';
    // The join state belongs to the code it was asked for.
    final mine = qr.target == wifi;
    final joining = mine && qr.isJoining;
    final joined = mine && qr.joined != null;
    final failure = mine ? qr.joinError : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ListTile(
          contentPadding: EdgeInsets.zero,
          leading: Icon(open ? Icons.wifi : Icons.wifi_lock),
          title: Text(wifi.ssid),
          subtitle: Text(
            [authLabel(wifi.auth), if (wifi.hidden) '隐藏网络'].join(' · '),
          ),
        ),
        if (open)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: Text('开放网络，无需密码', style: theme.textTheme.bodyMedium),
          )
        else
          Row(
            children: [
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.only(left: 16),
                  child: SelectableText(
                    _showKey ? wifi.password : '•' * wifi.password.length,
                    style: theme.textTheme.bodyLarge,
                  ),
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
                onPressed: () => _copy(context, wifi.password, '密码已复制'),
              ),
            ],
          ),
        const SizedBox(height: 4),
        if (widget.canJoin) ...[
          Wrap(
            spacing: 12,
            runSpacing: 4,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              FilledButton.icon(
                onPressed: joining ? null : () => qr.join(wifi),
                icon: joining
                    ? const SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      )
                    : Icon(joined ? Icons.check : Icons.wifi, size: 18),
                label: Text(
                  joining
                      ? '正在连接…'
                      : joined
                      ? '已连接，再连一次'
                      : '连接此网络',
                ),
              ),
              if (joining)
                Text(
                  '最多等 20 秒',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: scheme.onSurfaceVariant,
                  ),
                ),
            ],
          ),
          if (failure case final message?) ...[
            const SizedBox(height: 8),
            ErrorBanner(message),
          ],
        ] else
          Text(
            '这台设备上不能一键连接：复制密码后，到系统的 WiFi 设置里连接。',
            style: theme.textTheme.bodyMedium,
          ),
      ],
    );
  }
}

/// A code that names no network: shown as it is, to be copied.
class _OtherCode extends StatelessWidget {
  const _OtherCode({required this.payload});

  final String payload;

  @override
  Widget build(BuildContext context) {
    return ListTile(
      contentPadding: EdgeInsets.zero,
      leading: const Icon(Icons.qr_code),
      title: const Text('不是 WiFi 二维码'),
      subtitle: SelectableText(payload, maxLines: 3, minLines: 1),
      trailing: IconButton(
        tooltip: '复制内容',
        icon: const Icon(Icons.content_copy),
        onPressed: () => _copy(context, payload, '已复制'),
      ),
    );
  }
}

/// Writes the code for a network of the user's own.
class _Maker extends StatefulWidget {
  const _Maker({required this.qr});

  final QrController qr;

  @override
  State<_Maker> createState() => _MakerState();
}

class _MakerState extends State<_Maker> {
  final _ssid = TextEditingController();
  final _password = TextEditingController();
  bool _hidden = false;
  bool _showKey = false;
  String? _payload;
  String? _error;

  /// Where the code that was made is, to bring it into view.
  final _code = GlobalKey();

  @override
  void dispose() {
    _ssid.dispose();
    _password.dispose();
    super.dispose();
  }

  Future<void> _make() async {
    String? payload;
    String? error;
    try {
      payload = await widget.qr.payload(
        ssid: _ssid.text.trim(),
        password: _password.text,
        hidden: _hidden,
      );
    } catch (e) {
      error = describeError(e);
    }
    if (!mounted) return;
    setState(() {
      _payload = payload;
      _error = error;
    });
    if (payload == null) return;
    // On a short window the code lands below the form.
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted) return;
    final target = _code.currentContext;
    if (target != null && target.mounted) {
      await Scrollable.ensureVisible(
        target,
        alignment: 1,
        duration: const Duration(milliseconds: 250),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: scheme.onSurfaceVariant,
    );
    final payload = _payload;
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              '制作二维码',
              style: theme.textTheme.titleSmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 4),
            Text('把网络名和密码做成二维码，别人用手机相机一扫就能连上。', style: muted),
            const SizedBox(height: 12),
            TextField(
              controller: _ssid,
              decoration: const InputDecoration(
                labelText: '网络名（SSID）',
                hintText: '例如 xiaonan',
              ),
            ),
            const SizedBox(height: 4),
            TextField(
              controller: _password,
              obscureText: !_showKey,
              enableSuggestions: false,
              autocorrect: false,
              decoration: InputDecoration(
                labelText: '密码（开放网络留空）',
                suffixIcon: IconButton(
                  tooltip: _showKey ? '隐藏输入的密码' : '显示输入的密码',
                  icon: Icon(
                    _showKey ? Icons.visibility_off : Icons.visibility,
                  ),
                  onPressed: () => setState(() => _showKey = !_showKey),
                ),
              ),
            ),
            CheckboxListTile(
              dense: true,
              contentPadding: EdgeInsets.zero,
              controlAffinity: ListTileControlAffinity.leading,
              value: _hidden,
              onChanged: (value) => setState(() => _hidden = value ?? false),
              title: const Text('隐藏网络（不广播网络名）'),
            ),
            if (_error case final message?) ...[
              const SizedBox(height: 4),
              ErrorBanner(message),
            ],
            const SizedBox(height: 8),
            Align(
              alignment: Alignment.centerLeft,
              child: FilledButton.icon(
                onPressed: _make,
                icon: const Icon(Icons.qr_code, size: 18),
                label: const Text('生成二维码'),
              ),
            ),
            if (payload != null) _MadeCode(key: _code, payload: payload),
            const SizedBox(height: 4),
            Text('二维码里含明文密码，请勿转发给不信任的人。', style: muted),
          ],
        ),
      ),
    );
  }
}

/// The code that was made, with its text to copy.
class _MadeCode extends StatelessWidget {
  const _MadeCode({super.key, required this.payload});

  final String payload;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: scheme.onSurfaceVariant,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: 16),
        Center(
          child: ClipRRect(
            borderRadius: BorderRadius.circular(12),
            // Always black on white, whatever the theme: a camera has to
            // read it.
            child: QrImageView(
              data: payload,
              size: 220,
              backgroundColor: Colors.white,
              dataModuleStyle: const QrDataModuleStyle(color: Colors.black),
              eyeStyle: const QrEyeStyle(color: Colors.black),
            ),
          ),
        ),
        const SizedBox(height: 8),
        Text('用手机相机扫码即可连接', textAlign: TextAlign.center, style: muted),
        const SizedBox(height: 4),
        SelectableText(
          payload,
          textAlign: TextAlign.center,
          style: theme.textTheme.bodySmall?.copyWith(
            color: scheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 4),
        Center(
          child: TextButton.icon(
            onPressed: () => _copy(context, payload, '已复制'),
            icon: const Icon(Icons.content_copy, size: 18),
            label: const Text('复制二维码内容'),
          ),
        ),
      ],
    );
  }
}
