import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../../core/devices_controller.dart';
import '../../core/transfer_controller.dart';
import '../../src/rust/api/model.dart';
import '../transfer_format.dart';

/// The LAN share: the link phones open, what is offered, and what moves.
class TransferPage extends StatelessWidget {
  const TransferPage({
    super.key,
    required this.transfer,
    required this.devices,
  });

  final TransferController transfer;

  /// Names the machine's address on the LAN, which the share is served on.
  final DevicesController devices;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('互传')),
      body: ListenableBuilder(
        listenable: Listenable.merge([transfer, devices]),
        builder: (context, _) {
          final error = transfer.error;
          final on = transfer.isOn;
          return Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 760),
              child: ListView(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 24),
                children: [
                  const _Intro(),
                  const SizedBox(height: 12),
                  if (error != null) ...[
                    _ErrorLine(
                      message: error,
                      onDismiss: transfer.dismissError,
                    ),
                    const SizedBox(height: 12),
                  ],
                  if (on) ...[
                    _LinkCard(transfer: transfer),
                    const SizedBox(height: 12),
                  ],
                  _FilesCard(transfer: transfer),
                  const SizedBox(height: 12),
                  if (on) ...[
                    _JobsCard(transfer: transfer),
                    const SizedBox(height: 12),
                    _TextsCard(transfer: transfer),
                    const SizedBox(height: 12),
                    _RecordsCard(transfer: transfer),
                    const SizedBox(height: 16),
                    OutlinedButton.icon(
                      onPressed: transfer.stop,
                      icon: const Icon(Icons.close),
                      label: const Text('关闭互传'),
                    ),
                  ] else ...[
                    // What came and went stays in view after the share ends.
                    if (transfer.records.isNotEmpty) ...[
                      _RecordsCard(transfer: transfer),
                      const SizedBox(height: 12),
                    ],
                    _StartCard(transfer: transfer, host: _host),
                  ],
                ],
              ),
            ),
          );
        },
      ),
    );
  }

  String get _host => devices.primaryInterface?.ipv4 ?? '';
}

class _Intro extends StatelessWidget {
  const _Intro();

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 4),
      child: Text(
        '手机、平板或另一台电脑连上同一个 WiFi，扫码或在浏览器里打开链接，'
        '就能收发文件，对方不用装任何应用。',
        style: theme.textTheme.bodyMedium?.copyWith(
          color: theme.colorScheme.onSurfaceVariant,
        ),
      ),
    );
  }
}

/// The link, as a QR code to scan and as text to type or send.
class _LinkCard extends StatelessWidget {
  const _LinkCard({required this.transfer});

  final TransferController transfer;

  Future<void> _copy(BuildContext context) async {
    final url = transfer.url;
    if (url == null) return;
    await Clipboard.setData(ClipboardData(text: url));
    if (!context.mounted) return;
    ScaffoldMessenger.of(context)
        .showSnackBar(const SnackBar(content: Text('链接已复制')));
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final url = transfer.url ?? '';
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Center(
              child: ClipRRect(
                borderRadius: BorderRadius.circular(12),
                // Always black on white, whatever the theme: a camera has to
                // read it.
                child: QrImageView(
                  data: url,
                  size: 220,
                  backgroundColor: Colors.white,
                  dataModuleStyle: const QrDataModuleStyle(color: Colors.black),
                  eyeStyle: const QrEyeStyle(color: Colors.black),
                ),
              ),
            ),
            const SizedBox(height: 12),
            SelectableText(
              url,
              textAlign: TextAlign.center,
              style: theme.textTheme.bodyMedium?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 4),
            Text(
              '链接里带着口令，只在局域网内有效；关闭互传后立即失效。',
              textAlign: TextAlign.center,
              style: theme.textTheme.bodySmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
            if (!_isWindows) const SizedBox(height: 12),
            if (_isWindows) ...[
              const SizedBox(height: 8),
              Text(
                '如果手机打不开链接，请在 Windows 防火墙的提示里允许“专用网络”。',
                textAlign: TextAlign.center,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 4),
            ],
            const SizedBox(height: 8),
            Wrap(
              alignment: WrapAlignment.center,
              spacing: 8,
              children: [
                OutlinedButton.icon(
                  onPressed: () => _copy(context),
                  icon: const Icon(Icons.content_copy, size: 18),
                  label: const Text('复制链接'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  static bool get _isWindows => !kIsWeb && Platform.isWindows;
}

class _FilesCard extends StatelessWidget {
  const _FilesCard({required this.transfer});

  final TransferController transfer;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final files = transfer.files;
    return Card(
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    files.isEmpty
                        ? '要发送的文件'
                        : '要发送的文件 · ${files.length} 个 · 共 ${fileSizeLabel(transfer.totalSize.toInt())}',
                    style: theme.textTheme.titleSmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ),
                TextButton.icon(
                  onPressed:
                      transfer.state == TransferState.starting ||
                          transfer.isPicking
                      ? null
                      : transfer.addFiles,
                  icon: transfer.isPicking
                      ? const SizedBox(
                          width: 18,
                          height: 18,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.add, size: 18),
                  label: Text(transfer.isPicking ? '读取中…' : '添加文件'),
                ),
              ],
            ),
          ),
          if (files.isEmpty)
            const Padding(
              padding: EdgeInsets.fromLTRB(16, 0, 16, 16),
              child: Text('还没有选择文件。对方也能直接把文件发到这台设备。'),
            )
          else
            for (final (i, file) in files.indexed) ...[
              if (i > 0) const Divider(height: 1, indent: 16),
              ListTile(
                dense: true,
                leading: const Icon(Icons.insert_drive_file_outlined),
                title: Text(
                  file.name,
                  overflow: TextOverflow.ellipsis,
                  maxLines: 1,
                ),
                subtitle: Text(fileSizeLabel(file.size.toInt())),
                trailing: IconButton(
                  tooltip: '移除',
                  icon: const Icon(Icons.close),
                  onPressed: () => transfer.remove(file),
                ),
              ),
            ],
        ],
      ),
    );
  }
}

class _JobsCard extends StatelessWidget {
  const _JobsCard({required this.transfer});

  final TransferController transfer;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final jobs = transfer.jobs;
    return Card(
      margin: EdgeInsets.zero,
      child: jobs.isEmpty
          ? Padding(
              padding: const EdgeInsets.all(16),
              child: Text(
                '没有正在传输的文件',
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            )
          : Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final (i, job) in jobs.indexed) ...[
                  if (i > 0) const Divider(height: 1, indent: 16),
                  ListTile(
                    dense: true,
                    title: Text(
                      jobLabel(job),
                      overflow: TextOverflow.ellipsis,
                      maxLines: 1,
                    ),
                    subtitle: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        const SizedBox(height: 4),
                        LinearProgressIndicator(value: job.progress),
                        const SizedBox(height: 2),
                        Text(jobProgressLabel(job)),
                      ],
                    ),
                  ),
                ],
              ],
            ),
    );
  }
}

class _RecordsCard extends StatelessWidget {
  const _RecordsCard({required this.transfer});

  final TransferController transfer;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final records = transfer.records;
    final dir = transfer.receiveDir;
    return Card(
      margin: EdgeInsets.zero,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    '收发记录',
                    style: theme.textTheme.titleSmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ),
                if (dir.isNotEmpty && transfer.canRevealReceiveDir)
                  TextButton.icon(
                    onPressed: transfer.revealReceiveDir,
                    icon: const Icon(Icons.folder_open, size: 18),
                    label: const Text('打开接收文件夹'),
                  ),
              ],
            ),
          ),
          if (records.isEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
              child: Text(
                transfer.savesToDownloads
                    ? '接收的文件保存在系统的「下载」文件夹。'
                    : '接收的文件保存在：${dir.isEmpty ? '（未设置）' : dir}',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            )
          else
            for (final (i, record) in records.indexed) ...[
              if (i > 0) const Divider(height: 1, indent: 16),
              _record(theme, record),
            ],
        ],
      ),
    );
  }

  /// One finished file; where the host put it is worth saying, since that
  /// is not the folder the page names.
  Widget _record(ThemeData theme, TransferRecord record) {
    final saved = transfer.savedTo(record.name);
    return ListTile(
      dense: true,
      leading: Icon(
        record.direction == TransferDirection.receive
            ? Icons.download_done
            : Icons.upload_file_outlined,
        size: 20,
        color: record.failed ? theme.colorScheme.error : null,
      ),
      title: Text(
        recordLabel(record),
        overflow: TextOverflow.ellipsis,
        maxLines: 1,
      ),
      subtitle: saved == null
          ? null
          : Text('已存到 $saved', overflow: TextOverflow.ellipsis, maxLines: 1),
      trailing: Text(
        fileSizeLabel(record.bytes.toInt()),
        style: theme.textTheme.bodySmall,
      ),
    );
  }
}

/// Text both ways: what was left for the page to copy, and what the other
/// side sent.
class _TextsCard extends StatefulWidget {
  const _TextsCard({required this.transfer});

  final TransferController transfer;

  @override
  State<_TextsCard> createState() => _TextsCardState();
}

class _TextsCardState extends State<_TextsCard> {
  final _text = TextEditingController();

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _send([String? text]) async {
    final piece = text ?? _text.text;
    _text.clear();
    final added = await widget.transfer.addText(piece);
    if (!mounted || added || widget.transfer.error != null) return;
    // Nothing went out: the piece repeated the one before it.
    ScaffoldMessenger.of(context)
        .showSnackBar(const SnackBar(content: Text('和上一条相同，没有重复发送')));
  }

  /// Whatever text is on the clipboard goes out at once.
  Future<void> _paste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    if (!mounted || data == null) return;
    await _send(data.text);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final transfer = widget.transfer;
    return Card(
      margin: EdgeInsets.zero,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 8, 0),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    '文字',
                    style: theme.textTheme.titleSmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ),
                TextButton.icon(
                  onPressed: _paste,
                  icon: const Icon(Icons.content_paste, size: 18),
                  label: const Text('粘贴并发送'),
                ),
              ],
            ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 8, 8),
            child: TextField(
              controller: _text,
              minLines: 1,
              maxLines: 3,
              textInputAction: TextInputAction.newline,
              decoration: InputDecoration(
                labelText: '发到手机上的文字',
                hintText: '链接、验证码、地址…',
                suffixIcon: ListenableBuilder(
                  listenable: _text,
                  builder: (context, _) => IconButton(
                    tooltip: '发送',
                    icon: const Icon(Icons.send, size: 18),
                    onPressed: _text.text.trim().isEmpty ? null : () => _send(),
                  ),
                ),
              ),
            ),
          ),
          ..._lines(
            theme,
            '已发送到手机的文字',
            transfer.sharedTexts,
            empty: '还没有发过文字。',
          ),
          const Divider(height: 1, indent: 16),
          ..._lines(theme, '手机发来的文字', transfer.notes, empty: '还没有收到文字。'),
        ],
      ),
    );
  }

  /// A heading, then every piece of text with a way to copy it.
  List<Widget> _lines(
    ThemeData theme,
    String heading,
    List<String> texts, {
    required String empty,
  }) => [
    Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 4),
      child: Text(
        heading,
        style: theme.textTheme.bodySmall?.copyWith(
          color: theme.colorScheme.onSurfaceVariant,
        ),
      ),
    ),
    if (texts.isEmpty)
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
        child: Text(
          empty,
          style: theme.textTheme.bodyMedium?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      )
    else
      for (final text in texts.reversed) _TextTile(text: text),
  ];
}

/// One piece of text, selectable, with a button that copies it.
class _TextTile extends StatelessWidget {
  const _TextTile({required this.text});

  final String text;

  Future<void> _copy(BuildContext context) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (!context.mounted) return;
    ScaffoldMessenger.of(context)
        .showSnackBar(const SnackBar(content: Text('已复制')));
  }

  @override
  Widget build(BuildContext context) {
    return ListTile(
      dense: true,
      title: SelectableText(text),
      trailing: IconButton(
        tooltip: '复制',
        icon: const Icon(Icons.content_copy, size: 18),
        onPressed: () => _copy(context),
      ),
    );
  }
}

/// What has to be settled before sharing starts: where uploads go, and the
/// switch itself.
class _StartCard extends StatelessWidget {
  const _StartCard({required this.transfer, required this.host});

  final TransferController transfer;
  final String host;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final starting = transfer.state == TransferState.starting;
    final dir = transfer.receiveDir;
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.folder_outlined),
              title: const Text('接收的文件保存到'),
              subtitle: Text(
                dir.isEmpty
                    ? '未设置（下载文件夹不可用）'
                    : transfer.savesToDownloads
                    ? '系统的「下载」文件夹'
                    : dir,
              ),
              // Android has no folder dialog: files go to Downloads.
              trailing: transfer.canChooseReceiveDir
                  ? TextButton(
                      onPressed: starting ? null : transfer.chooseReceiveDir,
                      child: const Text('更改'),
                    )
                  : null,
            ),
            if (host.isEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: 8),
                child: Text(
                  '没有可用的局域网连接，连上 WiFi 或网线后再试。',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: scheme.error,
                  ),
                ),
              ),
            FilledButton.icon(
              onPressed: starting || host.isEmpty || dir.isEmpty
                  ? null
                  : () => transfer.start(host),
              icon: starting
                  ? const SizedBox(
                      width: 16,
                      height: 16,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    )
                  : const Icon(Icons.wifi_tethering, size: 18),
              label: Text(starting ? '正在开启…' : '开启互传'),
            ),
          ],
        ),
      ),
    );
  }
}

class _ErrorLine extends StatelessWidget {
  const _ErrorLine({required this.message, required this.onDismiss});

  final String message;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      padding: const EdgeInsets.fromLTRB(12, 4, 4, 4),
      decoration: BoxDecoration(
        color: theme.colorScheme.errorContainer,
        borderRadius: BorderRadius.circular(12),
      ),
      child: Row(
        children: [
          Icon(
            Icons.error_outline,
            size: 18,
            color: theme.colorScheme.onErrorContainer,
          ),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              message,
              style: TextStyle(color: theme.colorScheme.onErrorContainer),
            ),
          ),
          IconButton(
            tooltip: '关闭',
            icon: const Icon(Icons.close),
            onPressed: onDismiss,
          ),
        ],
      ),
    );
  }
}
