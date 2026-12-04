import 'package:material_ui/material_ui.dart';

import '../../core/network_controller.dart';
import 'network/channels_tab.dart';
import 'network/connection_tab.dart';
import 'network/profiles_tab.dart';

/// Network tab: the current Wi-Fi connection, the surrounding networks and
/// the saved profiles.
class NetworkPage extends StatelessWidget {
  const NetworkPage({super.key, required this.network});

  final NetworkController network;

  @override
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 3,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('网络'),
          bottom: const TabBar(
            tabs: [
              Tab(text: '当前连接'),
              Tab(text: '信道分析'),
              Tab(text: '已保存网络'),
            ],
          ),
        ),
        body: TabBarView(
          children: [
            _KeepAlive(child: ConnectionTab(network: network)),
            _KeepAlive(child: ChannelsTab(network: network)),
            _KeepAlive(child: ProfilesTab(network: network)),
          ],
        ),
      ),
    );
  }
}

/// Keeps a tab's state (scroll position, expanded rows) while another tab
/// is shown.
class _KeepAlive extends StatefulWidget {
  const _KeepAlive({required this.child});

  final Widget child;

  @override
  State<_KeepAlive> createState() => _KeepAliveState();
}

class _KeepAliveState extends State<_KeepAlive>
    with AutomaticKeepAliveClientMixin {
  @override
  bool get wantKeepAlive => true;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return widget.child;
  }
}
