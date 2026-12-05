import 'package:material_ui/material_ui.dart';

import '../../../core/tools_controller.dart';
import '../widgets/tab_keep_alive.dart';
import 'tools/diagnose_tab.dart';
import 'tools/dns_tab.dart';
import 'tools/ping_tab.dart';
import 'tools/ports_tab.dart';
import 'tools/speed_tab.dart';
import 'tools/trace_tab.dart';

/// Tools tab: the network tools, each on its own sub-tab. A tool keeps
/// running while another sub-tab is shown, so a slow scan is not lost by
/// looking at something else.
class ToolsPage extends StatefulWidget {
  const ToolsPage({super.key});

  @override
  State<ToolsPage> createState() => _ToolsPageState();
}

class _ToolsPageState extends State<ToolsPage> {
  final _diagnose = DiagnoseController();
  final _ping = PingController();
  final _trace = TraceController();
  final _ports = PortScanController();
  final _dns = DnsController();
  final _speed = SpeedController();

  @override
  void dispose() {
    for (final controller in [_diagnose, _ping, _trace, _ports, _dns, _speed]) {
      controller.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 6,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('工具'),
          bottom: const TabBar(
            isScrollable: true,
            tabs: [
              Tab(text: '诊断'),
              Tab(text: 'Ping'),
              Tab(text: '路由追踪'),
              Tab(text: '端口扫描'),
              Tab(text: 'DNS'),
              Tab(text: '测速'),
            ],
          ),
        ),
        body: TabBarView(
          children: [
            TabKeepAlive(child: DiagnoseTab(diagnose: _diagnose)),
            TabKeepAlive(child: PingTab(ping: _ping)),
            TabKeepAlive(child: TraceTab(trace: _trace)),
            TabKeepAlive(child: PortsTab(ports: _ports)),
            TabKeepAlive(child: DnsTab(dns: _dns)),
            TabKeepAlive(child: SpeedTab(speed: _speed)),
          ],
        ),
      ),
    );
  }
}
