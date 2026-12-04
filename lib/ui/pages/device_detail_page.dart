import 'package:material_ui/material_ui.dart';

import '../../core/devices_controller.dart';
import '../../core/device_types.dart';
import '../../core/device_view.dart';
import '../../core/errors.dart';
import '../../src/rust/api/model.dart';
import '../device_style.dart';

/// Everything known about one device, plus the form that labels it.
class DeviceDetailPage extends StatefulWidget {
  const DeviceDetailPage({super.key, required this.devices, required this.id});

  final DevicesController devices;
  final String id;

  @override
  State<DeviceDetailPage> createState() => _DeviceDetailPageState();
}

class _DeviceDetailPageState extends State<DeviceDetailPage> {
  late final TextEditingController _alias;
  late final TextEditingController _group;
  late final TextEditingController _note;
  late bool _known;
  bool _saving = false;

  @override
  void initState() {
    super.initState();
    final meta = widget.devices.viewOf(widget.id)?.meta;
    _alias = TextEditingController(text: meta?.alias ?? '');
    _group = TextEditingController(text: meta?.group ?? '');
    _note = TextEditingController(text: meta?.note ?? '');
    _known = meta?.known ?? false;
  }

  @override
  void dispose() {
    _alias.dispose();
    _group.dispose();
    _note.dispose();
    super.dispose();
  }

  DeviceView? get _view => widget.devices.viewOf(widget.id);

  bool get _dirty {
    final meta = _view?.meta;
    return _alias.text.trim() != (meta?.alias ?? '') ||
        _group.text.trim() != (meta?.group ?? '') ||
        _note.text.trim() != (meta?.note ?? '') ||
        _known != (meta?.known ?? false);
  }

  Future<void> _save() async {
    final view = _view;
    if (view == null) return;
    setState(() => _saving = true);
    try {
      await widget.devices.setMeta(
        widget.id,
        DeviceMeta(
          alias: _alias.text.trim(),
          icon: view.meta.icon,
          group: _group.text.trim(),
          known: _known,
          note: _note.text.trim(),
        ),
      );
      if (mounted) _toast('已保存');
    } catch (e) {
      if (mounted) _toast(describeError(e));
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _forget() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('忘记此设备？'),
        content: const Text('备注、分组和发现记录都会被删除，下次扫描到它会重新出现。'),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('忘记'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    try {
      await widget.devices.forget(widget.id);
      if (mounted) Navigator.of(context).pop();
    } catch (e) {
      if (mounted) _toast(describeError(e));
    }
  }

  void _toast(String text) {
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('设备详情')),
      body: ListenableBuilder(
        listenable: widget.devices,
        builder: (context, _) {
          final view = _view;
          if (view == null) {
            return const Center(child: Text('这台设备已被忘记'));
          }
          return Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 720),
              child: ListView(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 24),
                children: [
                  _Header(view),
                  const SizedBox(height: 16),
                  _Section(
                    title: '身份',
                    rows: [
                      ('IPv4 地址', view.ipv4),
                      ('MAC 地址', view.mac ?? '未知'),
                      if (view.macRandomized) ('MAC 类型', '随机地址（厂商不可查）'),
                      ('厂商', view.vendor ?? '未知'),
                      ('主机名', view.hostname ?? '未发现'),
                      if (view.model case final model?) ('型号', model),
                      ('类型', deviceTypeLabel(view.type)),
                      if (view.online) ('发现方式', viaLabel(view.via)),
                      if (view.rttMs case final rtt?) ('响应时间', '$rtt ms'),
                    ],
                  ),
                  const SizedBox(height: 16),
                  _Section(
                    title: '服务与端口',
                    rows: const [],
                    extra: view.services.isEmpty && view.openPorts.isEmpty
                        ? const Text('未发现开放端口或服务')
                        : Wrap(
                            spacing: 6,
                            runSpacing: 6,
                            children: [
                              for (final s in view.services)
                                Chip(label: Text(s)),
                              for (final p in view.openPorts)
                                Chip(label: Text(portLabel(p))),
                            ],
                          ),
                  ),
                  const SizedBox(height: 16),
                  _form(context, view),
                  if (view.firstSeen case final first?)
                    _Section(
                      title: '记录',
                      rows: [
                        ('首次发现', formatTime(first, withYear: true)),
                        if (view.lastSeen case final last?)
                          ('最近出现', formatTime(last, withYear: true)),
                      ],
                    ),
                ],
              ),
            ),
          );
        },
      ),
    );
  }

  Widget _form(BuildContext context, DeviceView view) {
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            TextField(
              controller: _alias,
              decoration: const InputDecoration(
                labelText: '别名',
                hintText: '给设备起个名字',
              ),
              onChanged: (_) => setState(() {}),
            ),
            const SizedBox(height: 8),
            TextField(
              controller: _group,
              decoration: const InputDecoration(
                labelText: '分组',
                hintText: '如：家人、客厅',
              ),
              onChanged: (_) => setState(() {}),
            ),
            const SizedBox(height: 8),
            TextField(
              controller: _note,
              maxLines: 3,
              decoration: const InputDecoration(labelText: '备注'),
              onChanged: (_) => setState(() {}),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('这是我的设备'),
              subtitle: const Text('标记后不再算作陌生设备'),
              value: _known,
              onChanged: (value) => setState(() => _known = value),
            ),
            Wrap(
              spacing: 8,
              children: [
                FilledButton.icon(
                  onPressed: _dirty && !_saving ? _save : null,
                  icon: _saving
                      ? const SizedBox(
                          width: 16,
                          height: 16,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.save_outlined, size: 18),
                  label: const Text('保存'),
                ),
                if (view.hasRecord)
                  TextButton(
                    onPressed: _saving ? null : _forget,
                    child: const Text('忘记此设备'),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header(this.view);

  final DeviceView view;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Row(
          children: [
            CircleAvatar(
              radius: 28,
              backgroundColor: view.online
                  ? scheme.primaryContainer
                  : scheme.surfaceContainerHighest,
              foregroundColor: view.online
                  ? scheme.onPrimaryContainer
                  : scheme.onSurfaceVariant,
              child: Icon(deviceIcon(view.type, view.meta.icon), size: 28),
            ),
            const SizedBox(width: 16),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    view.name,
                    style: theme.textTheme.titleLarge,
                    overflow: TextOverflow.ellipsis,
                  ),
                  const SizedBox(height: 2),
                  Text(
                    [
                      deviceTypeLabel(view.type),
                      view.ipv4,
                      view.online ? '在线' : '离线',
                    ].join(' · '),
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
            Icon(
              view.online ? Icons.circle : Icons.circle_outlined,
              size: 12,
              color: view.online ? Colors.green : scheme.outline,
            ),
          ],
        ),
      ),
    );
  }
}

class _Section extends StatelessWidget {
  const _Section({required this.title, required this.rows, this.extra});

  final String title;
  final List<(String, String)> rows;
  final Widget? extra;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Card(
      margin: EdgeInsets.zero,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Text(
              title,
              style: theme.textTheme.titleSmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ),
          for (final (i, (label, value)) in rows.indexed) ...[
            if (i > 0) const Divider(height: 1, indent: 16),
            ListTile(
              dense: true,
              title: Text(label),
              subtitle: SelectableText(value),
            ),
          ],
          if (extra != null)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
              child: extra,
            ),
        ],
      ),
    );
  }
}
