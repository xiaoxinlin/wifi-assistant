import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core/devices_controller.dart';
import '../../core/host_controller.dart';
import '../../core/network_controller.dart';
import '../../core/qr_controller.dart';
import '../../core/runtime.dart';
import '../../core/transfer_controller.dart';
import '../../core/watch_controller.dart';
import '../../platform/host_bridge.dart';
import '../../platform/wifi_source.dart';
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
///
/// On Android, where there is no tray, the host's platform layer stands in:
/// the Wi-Fi facts come from it, its notifications speak for the tray, its
/// service keeps the app running in the background while the watch or the
/// share page is on, and the back button then only leaves the screen.
class HomeShell extends StatefulWidget {
  const HomeShell({super.key, required this.runtime});

  final AppRuntime runtime;

  @override
  State<HomeShell> createState() => _HomeShellState();
}

class _HomeShellState extends State<HomeShell> with WidgetsBindingObserver {
  /// What the host provides besides the core.
  late final HostBridge _bridge = widget.runtime.bridge;
  final _devices = DevicesController();

  /// Where the Wi-Fi page's facts come from: the core, or Android's.
  late final _wifi = defaultWifiSource(_bridge);
  late final _network = NetworkController(source: _wifi);

  /// Joins the network a QR code names; the Wi-Fi page is re-read after.
  late final _qr = QrController(
    onJoined: _network.load,
    source: _wifi,
    // The core's own dialog where it has one; the system's picker elsewhere.
    choosePicture: _bridge.isAndroid ? _bridge.pickImage : null,
  );

  /// The watch is to keep going in the background for as long as it runs.
  late final _host = HostController(bridge: _bridge);
  late final _watch = WatchController(
    onStarted: () => _host.keepRunning('watch'),
    onStopped: () => _host.doneKeeping('watch'),
  );
  late final _transfer = TransferController.forPlatform(_bridge);
  bool _started = false;
  int _index = 0;
  StreamSubscription<PresenceEvent>? _notices;

  /// What the system says about the network the device is on.
  StreamSubscription<void>? _changes;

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
    WidgetsBinding.instance.addObserver(this);
    widget.runtime.addListener(_onRuntime);
    _notices = _watch.notices.listen(_onNotice);
    _watch.addListener(_followWatch);
    _transfer.addListener(_followTransfer);
    // The system knows first when the device moves to another network.
    _changes = _bridge.networkChanges().listen(_onNetworkChange);
    _onRuntime();
  }

  @override
  void didUpdateWidget(covariant HomeShell oldWidget) {
    super.didUpdateWidget(oldWidget);
    oldWidget.runtime.removeListener(_onRuntime);
    widget.runtime.addListener(_onRuntime);
    _onRuntime();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // Back from the system's settings: a permission may have been granted
    // or a switch turned on, which only a fresh read would show.
    if (state == AppLifecycleState.resumed && _bridge.isAndroid) {
      unawaited(_network.refreshConnection());
    }
  }

  void _onRuntime() {
    if (!widget.runtime.isReady || _started) return;
    _started = true;
    unawaited(_start());
  }

  Future<void> _start() async {
    _host.onBeforeExit = _watch.stop;
    _followTransfer();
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

  /// The share page is served however long it is on, wherever the user is
  /// looking: on Android that takes the host keeping the app alive.
  void _followTransfer() {
    unawaited(
      _transfer.isOn ? _host.keepRunning('share') : _host.doneKeeping('share'),
    );
  }

  /// Another network: what was read off the old one is read again.
  void _onNetworkChange(void _) {
    unawaited(widget.runtime.networkChanged());
    unawaited(_network.networkChanged());
    unawaited(_devices.scan());
  }

  /// A change the core says is worth telling. Seen in the window, by the
  /// tray icon on Windows, or as a system notification on Android when the
  /// window is not what the user is looking at.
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
          // A bar with an action would stay until tapped, and one that is
          // never dismissed covers the bottom of every page. This one goes
          // by itself; the action only has to be reachable while it is up.
          persist: false,
          duration: const Duration(seconds: 6),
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
    WidgetsBinding.instance.removeObserver(this);
    widget.runtime.removeListener(_onRuntime);
    _watch.removeListener(_followWatch);
    _transfer.removeListener(_followTransfer);
    unawaited(_notices?.cancel());
    unawaited(_changes?.cancel());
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
    final android = _bridge.isAndroid;
    final pages = [
      DevicesPage(runtime: widget.runtime, devices: _devices, watch: _watch),
      NetworkPage(
        network: _network,
        qr: _qr,
        host: _host,
        // The core joins by itself on Windows; Android's system does it
        // when its platform layer asks.
        canJoin: widget.runtime.caps?.wifiNative == true || android,
        // Only Windows keeps a picture on the clipboard an app may read.
        canReadClipboard: !android,
      ),
      const ToolsPage(),
      TransferPage(transfer: _transfer, devices: _devices),
      SettingsPage(runtime: widget.runtime, watch: _watch, host: _host),
    ];
    return ListenableBuilder(
      listenable: Listenable.merge([_watch, _transfer]),
      builder: (context, _) => PopScope(
        // On Android the back button would end the activity, and with it
        // everything running in it. While something is, it only leaves
        // the screen, the way the home button does.
        canPop: !(android && (_watch.isRunning || _transfer.isOn)),
        onPopInvokedWithResult: (didPop, _) {
          if (!didPop) unawaited(_host.moveToBackground());
        },
        child: LayoutBuilder(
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
        ),
      ),
    );
  }
}
