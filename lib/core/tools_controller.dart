import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/api/tools.dart';

import 'errors.dart';
import 'tool_run.dart';

/// Pings a host [count] times, one a second.
class PingController extends ToolRun {
  PingController({this.count = 10});

  final int count;

  /// The replies so far, in order.
  final replies = <PingReply>[];

  /// The host as it was asked for; [address] is what it resolved to.
  String host = '';

  /// The address the host name resolved to; empty until the first reply.
  String address = '';

  void start(String host) {
    final target = host.trim();
    if (target.isEmpty) {
      fail('请输入要 Ping 的域名或 IP 地址');
      return;
    }
    replies.clear();
    this.host = target;
    address = '';
    listen(
      toolsPing(host: target, count: count),
      stop: toolsPingStop,
      onEvent: (PingReply reply) {
        address = reply.address;
        replies.add(reply);
        changed();
      },
    );
  }
}

/// Traces the route to a host, showing one hop at a time.
class TraceController extends ToolRun {
  final hops = <TraceHop>[];

  /// How far to go before giving up on the destination.
  int maxHops = 30;

  void start(String host) {
    final target = host.trim();
    if (target.isEmpty) {
      fail('请输入要追踪的域名或 IP 地址');
      return;
    }
    hops.clear();
    listen(
      toolsTraceroute(host: target, maxHops: maxHops),
      stop: toolsTraceStop,
      onEvent: (TraceHop hop) {
        hops.add(hop);
        changed();
      },
    );
  }

  /// The hop the destination answered from, if it did.
  TraceHop? get reached => hops.where((hop) => hop.reached).firstOrNull;
}

/// Connects to the ports of a host and lists the open ones.
class PortScanController extends ToolRun {
  /// Open ports in the order they answered.
  final open = <int>[];
  int scanned = 0;
  int total = 0;

  /// How long the scan took; null while it has not finished.
  int? durationMs;

  void start(String host, String ports) {
    final target = host.trim();
    if (target.isEmpty) {
      fail('请输入要扫描的域名或 IP 地址');
      return;
    }
    if (ports.trim().isEmpty) {
      fail('请输入要扫描的端口');
      return;
    }
    open.clear();
    scanned = 0;
    total = 0;
    durationMs = null;
    listen(
      toolsPortScan(host: target, ports: ports.trim()),
      stop: toolsPortScanStop,
      onEvent: (PortEvent event) {
        scanned = event.scanned;
        total = event.total;
        switch (event.kind) {
          case PortEventKind.open:
            open.add(event.port);
          case PortEventKind.progress:
            break;
          case PortEventKind.done:
            durationMs = event.durationMs.toInt();
        }
        changed();
      },
    );
  }

  bool get isDone => durationMs != null;
}

/// Asks several DNS servers for the records of a name.
class DnsController extends ToolRun {
  /// One answer per server, in the order the servers were asked.
  final results = <DnsResult>[];

  /// The name that was asked about, as typed.
  String name = '';

  Future<void> query(String name, String rtype, List<String> servers) async {
    final target = name.trim();
    if (target.isEmpty) {
      fail('请输入要查询的域名或 IP 地址');
      return;
    }
    if (servers.isEmpty) {
      fail('请至少选择一个 DNS 服务器');
      return;
    }
    begin();
    results.clear();
    this.name = target;
    try {
      results.addAll(
        await toolsDnsQuery(name: target, rtype: rtype, servers: servers),
      );
      finish();
    } catch (e) {
      finish(describeError(e));
    }
  }
}

/// Downloads and uploads against a speed-test endpoint.
class SpeedController extends ToolRun {
  /// The endpoints the core knows, by name.
  List<SpeedNode> nodes = const [];

  int nodeIndex = 0;
  String phase = '';
  double mbps = 0;
  double progress = 0;

  /// Speeds reported during the test, oldest first.
  final samples = <double>[];

  /// How many of the samples belong to the download phase.
  int split = 0;

  /// The outcome, once the test is over.
  SpeedResult? result;

  SpeedNode? get node => nodes.isEmpty ? null : nodes[nodeIndex];

  Future<void> loadNodes() async {
    try {
      nodes = await toolsSpeedNodes();
    } catch (_) {
      // The test itself reports why the core is unreachable.
    }
    changed();
  }

  void start() {
    result = null;
    samples.clear();
    split = 0;
    phase = 'ping';
    mbps = 0;
    progress = 0;
    listen(
      toolsSpeedTest(nodeIndex: nodeIndex),
      stop: toolsSpeedStop,
      onEvent: (SpeedEvent event) {
        phase = event.phase;
        progress = event.progress;
        if (event.phase == 'download' || event.phase == 'upload') {
          mbps = event.mbps;
          samples.add(event.mbps);
          if (event.phase == 'download') split = samples.length;
        }
        if (event.result case final outcome?) result = outcome;
        changed();
      },
    );
  }
}

/// Runs the diagnosis checks and keeps what each of them said.
class DiagnoseController extends ToolRun {
  /// The checks in the order they finished.
  final checks = <DiagnoseCheck>[];

  /// The closing verdict; empty until the diagnosis is over.
  String summary = '';

  bool get isDone => summary.isNotEmpty;

  /// The worst status among the finished checks.
  String get worstStatus => checks.any((c) => c.status == 'fail')
      ? 'fail'
      : checks.any((c) => c.status == 'warn')
      ? 'warn'
      : 'ok';

  void start() {
    checks.clear();
    summary = '';
    // The checks take a few seconds and stop on their own.
    listen(
      toolsDiagnose(),
      stop: () async {},
      onEvent: (DiagnoseEvent event) {
        if (event.check case final check?) checks.add(check);
        if (event.done) summary = event.summary;
        changed();
      },
    );
  }
}
