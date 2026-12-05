import 'package:flutter_test/flutter_test.dart';
import 'package:wifi_assistant/core/tools_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/charts/nice_scale.dart';
import 'package:wifi_assistant/ui/tools_format.dart';

import 'support/fake_api.dart';

void main() {
  setUp(RustLib.dispose);

  /// Puts a fake core in place and returns it, to script and to inspect.
  FakeApi core() {
    final fake = FakeApi();
    RustLib.initMock(api: fake);
    return fake;
  }

  group('runs', () {
    test('a run ends when the core closes its stream', () async {
      final fake = core();
      final ping = PingController();
      addTearDown(ping.dispose);
      fake.toolScripts['tools-ping'] = [replyOf(1, 1), replyOf(2, null)];

      ping.start(' 192.168.1.1 ');
      expect(ping.isRunning, isTrue);
      expect(ping.replies, isEmpty);
      await pumpEventQueue();

      expect(ping.isRunning, isFalse);
      expect(ping.isStopped, isFalse);
      expect(ping.error, isNull);
      expect(ping.replies.map((r) => r.seq), [1, 2]);
      expect(ping.address, '192.168.1.1');
      expect(fake.toolArgs['tools-ping'], {'host': '192.168.1.1', 'count': 10});
    });

    test('a failure names its cause', () async {
      final fake = core();
      final ping = PingController();
      addTearDown(ping.dispose);
      ping.start('nope.invalid');

      fake.heldTools['tools-ping']!.addError('无法解析主机：nope.invalid');
      fake.closeTool('tools-ping');
      await pumpEventQueue();

      expect(ping.isRunning, isFalse);
      expect(ping.error, '无法解析主机：nope.invalid');
    });

    test('stopping asks the core, and the run ends when it does', () async {
      final fake = core();
      final ping = PingController();
      addTearDown(ping.dispose);
      ping.start('192.168.1.1');

      await ping.stop();
      expect(ping.isStopped, isTrue);
      expect(ping.isRunning, isTrue, reason: 'until the core ends it');
      expect(fake.calls, ['tools-ping', 'tools-ping-stop']);

      fake.closeTool('tools-ping');
      await pumpEventQueue();
      expect(ping.isRunning, isFalse);
      expect(ping.isStopped, isTrue);
      expect(ping.error, isNull);
    });

    test('empty input never reaches the core', () async {
      final fake = core();
      final ping = PingController();
      addTearDown(ping.dispose);

      ping.start('   ');
      expect(ping.error, '请输入要 Ping 的域名或 IP 地址');
      expect(fake.calls, isEmpty);
    });
  });

  group('tools', () {
    test('traceroute lists hops in order and finds the destination', () async {
      final fake = core();
      final trace = TraceController()..maxHops = 16;
      addTearDown(trace.dispose);
      fake.toolScripts['tools-trace'] = [
        hopOf(1, '192.168.1.1', [0, 1, 0]),
        silentHop(2),
        hopOf(3, '119.29.29.29', [31, 31, 31], done: true),
      ];

      trace.start('www.baidu.com');
      await pumpEventQueue();

      expect(trace.hops.map((h) => h.hop), [1, 2, 3]);
      expect(trace.reached?.addresses, ['119.29.29.29']);
      expect(trace.isRunning, isFalse);
      expect(fake.toolArgs['tools-trace'], {
        'host': 'www.baidu.com',
        'maxHops': 16,
      });
    });

    test('a trace may end without the destination', () async {
      final fake = core();
      final trace = TraceController();
      addTearDown(trace.dispose);
      fake.toolScripts['tools-trace'] = [
        hopOf(1, '192.168.1.1', [1, 1, 1]),
        silentHop(2, done: true),
      ];

      trace.start('10.255.255.1');
      await pumpEventQueue();

      expect(trace.hops.length, 2);
      expect(trace.hops.last.done, isTrue, reason: 'the hop limit was hit');
      expect(trace.reached, isNull);
      expect(trace.isRunning, isFalse);
    });

    test('port scan lists open ports and its progress', () async {
      final fake = core();
      final ports = PortScanController();
      addTearDown(ports.dispose);
      fake.toolScripts['tools-ports'] = [
        portEvent(PortEventKind.open, 80, 10, 1024),
        portEvent(PortEventKind.progress, 0, 128, 1024),
        portEvent(PortEventKind.done, 0, 1024, 1024),
      ];

      ports.start('192.168.1.1', '1-1024');
      expect(ports.isDone, isFalse);
      await pumpEventQueue();

      expect(ports.open, [80]);
      expect((ports.scanned, ports.total), (1024, 1024));
      expect(ports.durationMs, 400);
      expect(ports.isDone, isTrue);
      expect(fake.toolArgs['tools-ports'], {
        'host': '192.168.1.1',
        'ports': '1-1024',
      });
    });

    test('DNS keeps one answer per server, or its error', () async {
      final fake = core();
      final dns = DnsController();
      addTearDown(dns.dispose);
      fake.dnsResults = [
        const DnsResult(
          server: 'system',
          rttMs: 6,
          records: [
            DnsRecord(
              name: 'www.baidu.com',
              rtype: 'A',
              ttl: 60,
              data: '110.242.68.3',
            ),
          ],
        ),
        const DnsResult(server: '1.1.1.1', records: [], error: '2000 毫秒内没有应答'),
      ];

      await dns.query(' www.baidu.com ', 'A', ['system', '1.1.1.1']);
      expect(dns.isRunning, isFalse);
      expect(dns.error, isNull);
      expect(dns.results.map((r) => r.server), ['system', '1.1.1.1']);
      expect(dns.results[1].error, '2000 毫秒内没有应答');
      expect(dns.name, 'www.baidu.com');
      expect(fake.toolArgs['tools-dns'], {
        'name': 'www.baidu.com',
        'rtype': 'A',
        'servers': ['system', '1.1.1.1'],
      });

      fake.dnsError = '不支持的记录类型「X」';
      await dns.query('www.baidu.com', 'X', ['system']);
      expect(dns.error, '不支持的记录类型「X」');

      fake.dnsError = null;
      await dns.query('www.baidu.com', 'A', []);
      expect(dns.error, '请至少选择一个 DNS 服务器');
      await dns.query(' ', 'A', ['system']);
      expect(dns.error, '请输入要查询的域名或 IP 地址');
    });

    test('speed test follows its phases and keeps the result', () async {
      final fake = core();
      final speed = SpeedController();
      addTearDown(speed.dispose);
      fake.speedNodes = const [
        SpeedNode(
          name: 'Cloudflare',
          downloadUrl: 'https://speed.example/__down?bytes=1',
          uploadUrl: 'https://speed.example/__up',
        ),
      ];
      fake.toolScripts['tools-speed'] = [
        speedEventOf('ping', 0, 0),
        speedEventOf('download', 10, 0.1),
        speedEventOf('download', 20, 0.5),
        speedEventOf('upload', 5, 0.6),
        SpeedEvent(
          phase: 'done',
          mbps: 0,
          progress: 1,
          result: SpeedResult(
            node: 'Cloudflare',
            pingMs: 20,
            downloadMbps: 100.5,
            uploadMbps: 30.5,
          ),
        ),
      ];

      await speed.loadNodes();
      expect(speed.node?.name, 'Cloudflare');

      speed.start();
      await pumpEventQueue();
      expect(speed.isRunning, isFalse);
      expect(speed.samples, [10, 20, 5]);
      expect(speed.split, 2, reason: 'the first two were the download');
      expect(speed.progress, 1);
      expect(speed.result?.downloadMbps, 100.5);
      expect(speed.result?.pingMs, 20);
      expect(fake.toolArgs['tools-speed'], {'nodeIndex': 0});
    });

    test('diagnosis keeps the checks and the verdict', () async {
      final fake = core();
      final diagnose = DiagnoseController();
      addTearDown(diagnose.dispose);
      fake.toolScripts['tools-diagnose'] = [
        DiagnoseEvent(
          check: checkOf('network', 'ok', title: '网络连接'),
          done: false,
          summary: '',
        ),
        DiagnoseEvent(
          check: checkOf('gateway', 'warn', advice: '重启路由器', title: '网关'),
          done: false,
          summary: '',
        ),
        diagnoseDone('网关有丢包'),
      ];

      diagnose.start();
      expect(diagnose.isDone, isFalse);
      await pumpEventQueue();

      expect(diagnose.checks.map((c) => c.id), ['network', 'gateway']);
      expect(diagnose.summary, '网关有丢包');
      expect(diagnose.worstStatus, 'warn');
      expect(diagnose.isDone, isTrue);
    });
  });

  group('formatting', () {
    test('round-trip times read as the tools print them', () {
      expect(rttLabel(null), '超时');
      expect(rttLabel(0), '<1 ms');
      expect(rttLabel(12), '12 ms');
      expect(mbpsLabel(106.2), '106.2 Mbit/s');
      expect(mbpsLabel(0), '0.0 Mbit/s');
    });

    test('ping statistics are those of the replies so far', () {
      final stats = pingStats([
        replyOf(1, 0),
        replyOf(2, null),
        replyOf(3, 12),
        replyOf(4, 4),
      ]);
      expect(stats.sent, 4);
      expect(stats.received, 3);
      expect(stats.lossPercent, 25);
      expect((stats.minMs, stats.avgMs, stats.maxMs), (0, 5, 12));

      final none = pingStats([]);
      expect((none.sent, none.received, none.lossPercent), (0, 0, 0));
      final lost = pingStats([replyOf(1, null)]);
      expect(lost.lossPercent, 100);
    });

    test('servers, ports and phases have readable names', () {
      expect(dnsServerLabel('223.5.5.5'), '阿里 DNS');
      expect(dnsServerLabel('9.9.9.9'), '9.9.9.9');
      expect(portService(80), 'HTTP');
      expect(portService(3389), '远程桌面');
      expect(portService(65000), '');
      expect(speedPhaseLabel('download'), '下载速度');
      expect(speedPhaseLabel('done'), '测试完成');
    });

    test('chart ceilings are round numbers', () {
      expect(niceCeil(0.4), 1);
      expect(niceCeil(1), 1);
      expect(niceCeil(3), 5);
      expect(niceCeil(7), 10);
      expect(niceCeil(12), 20);
      expect(niceCeil(80), 100);
      expect(niceCeil(220), 250);
      expect(niceCeil(251), 500);
      expect(niceCeil(310), 500);
      expect(niceCeil(1000), 1000);
    });
  });
}
