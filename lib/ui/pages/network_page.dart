import 'package:material_ui/material_ui.dart';

import '../../core/network_controller.dart';
import '../../core/qr_controller.dart';
import '../widgets/tab_keep_alive.dart';
import 'network/channels_tab.dart';
import 'network/connection_tab.dart';
import 'network/profiles_tab.dart';
import 'network/qr_tab.dart';

/// Network tab: the current Wi-Fi connection, the surrounding networks, the
/// saved profiles, and join QR codes.
class NetworkPage extends StatelessWidget {
  const NetworkPage({
    super.key,
    required this.network,
    required this.qr,
    this.canJoin = false,
  });

  final NetworkController network;

  /// Reads join QR codes and joins the networks they name.
  final QrController qr;

  /// Whether this device joins a network by itself.
  final bool canJoin;

  @override
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 4,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('网络'),
          bottom: const TabBar(
            tabs: [
              Tab(text: '当前连接'),
              Tab(text: '信道分析'),
              Tab(text: '已保存网络'),
              Tab(text: '二维码'),
            ],
          ),
        ),
        body: TabBarView(
          children: [
            TabKeepAlive(child: ConnectionTab(network: network)),
            TabKeepAlive(child: ChannelsTab(network: network)),
            TabKeepAlive(child: ProfilesTab(network: network)),
            TabKeepAlive(
              child: QrTab(qr: qr, canJoin: canJoin),
            ),
          ],
        ),
      ),
    );
  }
}
