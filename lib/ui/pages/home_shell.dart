import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core/devices_controller.dart';
import '../../core/network_controller.dart';
import '../../core/qr_controller.dart';
import '../../core/runtime.dart';
import '../../core/transfer_controller.dart';
import '../../core/watch_controller.dart';
import '../../core/host_controller.dart';
import '../../src/rust/api/model.dart';
import '../watch_format.dart';
import 'devices_page.dart';
import 'network_page.dart';
import 'settings_page.dart';
import 'tools_page.dart';
import 'transfer_page.dart';

class _Destination {
  const _Destination({required this.icon, required this.label});

  final IconData icon;
  final String label;
}

const _destinations = [
  _Destination(icon: Icons.devices_outlined, label: '设备'),
  _Destination(icon: Icons.wifi_outlined, label: '网络'),
  _Destination(icon: Icons.handyman_outlined, label: '工具'),
  _Destination(icon: Icons.swap_horiz, label: '互传'),
  _Destination(icon: Icons.settings_outlined, label: '设置'),
];

/// Adaptive navigation chrome around the five top-level pages.
///
/// The pages live in an [IndexedStack] so each keeps its state (and its live
/// streams) while another tab is shown. Widths of 840+ get a side rail.
///
/// The shell owns the [DevicesController] and the [NetworkController]: the
/// first LAN sweep starts by itself as soon as the Rust core is up, and the
/// Wi-Fi signal is recorded only while the Network tab is on screen.
///
/// It also owns the background watch and the tray icon, and shows what the
/// watch reports: a message in the window while the user is looking at it,
/// a balloon next to the tray icon otherwise.
class HomeShell extends StatefulWidget {
  const HomeShell({super.key, required this.runtime});

  final AppRuntime runtime;

  @override
  State<HomeShell> createState() => _HomeShellState();
}

class _HomeShellState extends State<HomeShell> {
  final _devices = DevicesController();
  final _network = NetworkController();

  /// Joins the network a QR code names; the Wi-Fi page is re-read after.
  late final _qr = QrController(onJoined: _network.load);
  final _watch = WatchController();
  final _host = HostController();
  final _transfer = TransferController();
  bool _started = false;
  int _index = 0;
  StreamSubscription<PresenceEvent>? _notices;

  /// The last sweep of the watch the device list took over.
  int _adopted = 0;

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
    _notices = _watch.notices.listen(_onNotice);
    _watch.addListener(_followWatch);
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
    _host.onBeforeExit = _watch.stop;
    unawaited(_host.start(traySupported: widget.runtime.caps?.tray == true));
    unawaited(_watch.load());
    unawaited(_network.load());
    unawaited(_transfer.load());
    try {
      await _devices.load();
    } catch (_) {
      // The first sweep reports why the network is unusable.
    }
    if (mounted) await _devices.scan();
  }

  /// Every sweep of the watch becomes what the device list shows.
  void _followWatch() {
    final sweep = _watch.sweep;
    if (sweep == null || sweep.serial == _adopted) return;
    _adopted = sweep.serial;
    _devices.adoptSweep(sweep.summary, sweep.devices);
  }

  /// A change the core says is worth telling. Seen in the window, or by the
  /// tray icon when the window is not what the user is looking at.
  void _onNotice(PresenceEvent change) {
    if (!mounted) return;
    final title = noticeTitle(change);
    // An alias the user gave beats whatever was learnt at the time; short
    // of that, what the sweep just saw is the better name.
    final view = _devices.viewOf(change.id);
    final body = noticeBody(
      change,
      name: view != null && view.meta.alias.trim().isNotEmpty
          ? view.name
          : null,
    );
    final inFront =
        !_host.isHidden &&
        const {
          null,
          AppLifecycleState.resumed,
        }.contains(WidgetsBinding.instance.lifecycleState);
    if (inFront) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text('$title：$body'),
          action: SnackBarAction(
            label: '扫描',
            onPressed: () => unawaited(_devices.scan()),
          ),
        ),
      );
    } else {
      unawaited(
        _host.notify(title: title, body: body, warning: change.firstTime),
      );
    }
  }

  @override
  void dispose() {
    widget.runtime.removeListener(_onRuntime);
    _watch.removeListener(_followWatch);
    unawaited(_notices?.cancel());
    _devices.dispose();
    _network.dispose();
    _qr.dispose();
    _watch.dispose();
    _host.dispose();
    _transfer.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final pages = [
      DevicesPage(runtime: widget.runtime, devices: _devices, watch: _watch),
      NetworkPage(
        network: _network,
        qr: _qr,
        canJoin: widget.runtime.caps?.wifiNative == true,
      ),
      const ToolsPage(),
      TransferPage(transfer: _transfer, devices: _devices),
      SettingsPage(runtime: widget.runtime, watch: _watch, host: _host),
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
