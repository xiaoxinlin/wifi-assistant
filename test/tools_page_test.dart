import 'package:flutter_test/flutter_test.dart';

import 'package:material_ui/material_ui.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';
import 'package:wifi_assistant/ui/pages/tools_page.dart';

import 'support/fake_api.dart';

void main() {
  setUp(RustLib.dispose);

  /// Shows the tools page on a tall window and returns the fake core.
  Future<FakeApi> pumpTools(WidgetTester tester) async {
    final fake = FakeApi();
    RustLib.initMock(api: fake);
    tester.view.physicalSize = const Size(1100, 2200);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(useMaterial3: true),
        home: const ToolsPage(),
      ),
    );
    await tester.pumpAndSettle();
    return fake;
  }

  Future<void> openTab(WidgetTester tester, String label) async {
    await tester.tap(find.widgetWithText(Tab, label));
    await tester.pumpAndSettle();
  }

  /// Types [text] into the first field and presses the run button.
  Future<void> runWith(WidgetTester tester, String text, String button) async {
    await tester.enterText(find.byType(TextField).first, text);
    await tester.tap(find.text(button));
    await tester.pump();
  }

  testWidgets('every tool says how to start before anything ran', (
    tester,
  ) async {
    await pumpTools(tester);

    expect(find.widgetWithText(Tab, '诊断'), findsOneWidget);
    expect(find.widgetWithText(Tab, '测速'), findsOneWidget);
    final hints = [
      ('诊断', '点「开始诊断」'),
      ('Ping', '输入地址后点「开始」'),
      ('路由追踪', '看数据包到目标要经过哪些路由器'),
      ('端口扫描', '看这台设备开放了哪些端口'),
      ('DNS', '看各个 DNS 服务器各返回了什么记录'),
    ];
    for (final (tab, hint) in hints) {
      await openTab(tester, tab);
      expect(find.textContaining(hint), findsOneWidget);
    }
  });

  testWidgets('ping replies become live statistics', (tester) async {
    final fake = await pumpTools(tester);
    await openTab(tester, 'Ping');
    fake.toolScripts['tools-ping'] = [
      replyOf(1, 1),
      replyOf(2, null, ttl: 0),
      replyOf(3, 2),
    ];

    await runWith(tester, '192.168.1.1', '开始');
    await tester.pumpAndSettle();

    expect(fake.toolArgs['tools-ping'], {'host': '192.168.1.1', 'count': 10});
    expect(find.text('Ping 192.168.1.1'), findsOneWidget);
    expect(find.text('33%'), findsOneWidget, reason: 'one of three lost');
    expect(find.text('超时'), findsOneWidget);
    expect(find.text('TTL 64'), findsNWidgets(2));
    // The button is back for another run once this one is over.
    expect(find.text('开始'), findsOneWidget);
  });

  testWidgets('a ping that cannot resolve its host says so', (tester) async {
    final fake = await pumpTools(tester);
    await openTab(tester, 'Ping');

    await runWith(tester, 'nope.invalid', '开始');
    expect(find.text('停止'), findsOneWidget);
    fake.heldTools['tools-ping']!.addError('无法解析主机：nope.invalid');
    fake.closeTool('tools-ping');
    await tester.pumpAndSettle();

    expect(find.text('无法解析主机：nope.invalid'), findsOneWidget);
    expect(find.text('开始'), findsOneWidget);
  });

  testWidgets('stopping a ping asks the core first', (tester) async {
    final fake = await pumpTools(tester);
    await openTab(tester, 'Ping');

    await runWith(tester, '192.168.1.1', '开始');
    await tester.tap(find.text('停止'));
    await tester.pump();
    expect(fake.calls, ['tools-ping', 'tools-ping-stop']);
    expect(find.text('正在停止…'), findsOneWidget);

    fake.closeTool('tools-ping');
    await tester.pumpAndSettle();
    expect(find.text('已停止'), findsOneWidget);
  });

  testWidgets('traceroute lists the hops and marks the destination', (
    tester,
  ) async {
    final fake = await pumpTools(tester);
    await openTab(tester, '路由追踪');
    fake.toolScripts['tools-trace'] = [
      hopOf(1, '192.168.1.1', [0, 1, 0]),
      silentHop(2),
      hopOf(3, '119.29.29.29', [31, 31, 31], done: true),
    ];

    await runWith(tester, '119.29.29.29', '开始');
    await tester.pumpAndSettle();

    expect(fake.toolArgs['tools-trace'], {
      'host': '119.29.29.29',
      'maxHops': 30,
    });
    expect(find.text('192.168.1.1'), findsOneWidget);
    // Once in the input field, once as the hop that answered.
    expect(find.text('119.29.29.29'), findsNWidgets(2));
    expect(find.text('无响应'), findsOneWidget);
    expect(find.text('<1 ms  1 ms  <1 ms'), findsOneWidget);
    expect(find.text('目标'), findsOneWidget);
    expect(find.textContaining('没有到达目标'), findsNothing);
  });

  testWidgets('a trace that falls short of the target says so', (tester) async {
    final fake = await pumpTools(tester);
    await openTab(tester, '路由追踪');
    fake.toolScripts['tools-trace'] = [silentHop(1, done: true)];

    await runWith(tester, '10.255.255.1', '开始');
    await tester.pumpAndSettle();

    expect(find.textContaining('在 1 跳内没有到达目标'), findsOneWidget);
  });

  testWidgets('port scan lists open ports with their service', (tester) async {
    final fake = await pumpTools(tester);
    await openTab(tester, '端口扫描');
    fake.toolScripts['tools-ports'] = [
      portEvent(PortEventKind.open, 443, 5, 30),
      portEvent(PortEventKind.open, 80, 10, 30),
      portEvent(PortEventKind.done, 0, 30, 30),
    ];

    // A preset fills the port field in.
    await tester.tap(find.text('常见 30 个'));
    await tester.pumpAndSettle();
    await runWith(tester, '192.168.1.1', '开始');
    await tester.pumpAndSettle();

    expect(fake.toolArgs['tools-ports'], {
      'host': '192.168.1.1',
      'ports': 'top',
    });
    expect(find.text('HTTP'), findsOneWidget);
    expect(find.text('HTTPS'), findsOneWidget);
    expect(find.text('80'), findsOneWidget);
    expect(find.text('开放 2'), findsOneWidget);
    expect(find.textContaining('用时 0.4 秒'), findsOneWidget);
  });

  testWidgets('a port scan with nothing open says that too', (tester) async {
    final fake = await pumpTools(tester);
    await openTab(tester, '端口扫描');
    fake.toolScripts['tools-ports'] = [
      portEvent(PortEventKind.done, 0, 30, 30),
    ];

    await tester.tap(find.text('1-1024'));
    await tester.pumpAndSettle();
    await runWith(tester, '192.168.1.254', '开始');
    await tester.pumpAndSettle();

    expect(fake.toolArgs['tools-ports']?['ports'], '1-1024');
    expect(find.text('没有发现开放的端口。'), findsOneWidget);
  });

  testWidgets('DNS compares the selected servers', (tester) async {
    final fake = await pumpTools(tester);
    await openTab(tester, 'DNS');
    fake.dnsResults = [
      const DnsResult(
        server: 'system',
        rttMs: 6,
        records: [
          DnsRecord(
            name: 'www.a.shifen.com',
            rtype: 'A',
            ttl: 50,
            data: '157.148.69.151',
          ),
        ],
      ),
      const DnsResult(server: '1.1.1.1', records: [], error: '2000 毫秒内没有应答'),
    ];

    await tester.tap(find.text('Cloudflare'));
    await tester.pumpAndSettle();
    await runWith(tester, 'www.baidu.com', '查询');
    await tester.pumpAndSettle();

    expect(fake.toolArgs['tools-dns'], {
      'name': 'www.baidu.com',
      'rtype': 'A',
      'servers': ['system', '223.5.5.5', '1.1.1.1'],
    });
    expect(find.text('6 ms'), findsOneWidget);
    expect(find.text('157.148.69.151'), findsOneWidget);
    expect(
      find.textContaining('A · TTL 50 · www.a.shifen.com'),
      findsOneWidget,
    );
    expect(find.text('2000 毫秒内没有应答'), findsOneWidget);
  });

  testWidgets('speed test shows its phases, then the numbers', (tester) async {
    final fake = await pumpTools(tester);
    fake.speedNodes = const [
      SpeedNode(
        name: 'Cloudflare',
        downloadUrl: 'https://speed.example/__down?bytes=1',
        uploadUrl: 'https://speed.example/__up',
      ),
    ];
    await openTab(tester, '测速');
    expect(find.text('节点：Cloudflare'), findsOneWidget);
    expect(fake.calls, ['tools-speed-nodes']);

    await tester.tap(find.text('开始测速'));
    await tester.pump();
    expect(find.text('正在测量延迟…'), findsOneWidget);

    fake.emitTool('tools-speed', speedEventOf('download', 50, 0.25));
    await tester.pump();
    expect(find.text('下载速度'), findsOneWidget);
    expect(find.text('50.0 Mbit/s'), findsOneWidget);

    fake.emitTool(
      'tools-speed',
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
    );
    fake.closeTool('tools-speed');
    await tester.pumpAndSettle();

    expect(find.text('100.5 Mbit/s'), findsOneWidget);
    expect(find.text('30.5 Mbit/s'), findsOneWidget);
    expect(find.text('20 ms'), findsOneWidget);
    expect(find.text('测试完成'), findsNothing, reason: 'the gauge steps aside');
  });

  testWidgets('diagnosis shows each check and the verdict', (tester) async {
    final fake = await pumpTools(tester);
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

    await tester.tap(find.text('开始诊断'));
    await tester.pumpAndSettle();

    expect(find.text('网络连接'), findsOneWidget);
    expect(find.text('网关'), findsOneWidget);
    expect(find.text('建议：重启路由器'), findsOneWidget);
    expect(find.text('网关有丢包'), findsOneWidget);
    expect(find.text('开始诊断'), findsOneWidget);
  });
}
