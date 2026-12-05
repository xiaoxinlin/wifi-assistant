import 'dart:math' as math;

import 'package:wifi_assistant/src/rust/api/model.dart';

/// A round-trip time as the tools show it: "超时" for no answer, "<1 ms"
/// for anything under a millisecond (the core reports those as 0).
String rttLabel(int? ms) => switch (ms) {
  null => '超时',
  0 => '<1 ms',
  _ => '$ms ms',
};

/// Speed in Mbit/s with one decimal.
String mbpsLabel(double mbps) => '${mbps.toStringAsFixed(1)} Mbit/s';

/// Statistics of the ping replies so far; what Windows `ping` prints at
/// the end, live.
PingStats pingStats(List<PingReply> replies) {
  final times = [for (final reply in replies) ?reply.rttMs];
  if (times.isEmpty) {
    return PingStats(
      sent: replies.length,
      received: 0,
      lossPercent: replies.isEmpty ? 0 : 100,
      minMs: 0,
      avgMs: 0,
      maxMs: 0,
    );
  }
  return PingStats(
    sent: replies.length,
    received: times.length,
    lossPercent: (replies.length - times.length) * 100 ~/ replies.length,
    minMs: times.reduce(math.min),
    avgMs: times.reduce((a, b) => a + b) ~/ times.length,
    maxMs: times.reduce(math.max),
  );
}

/// What the speed test is doing while it reports a phase.
String speedPhaseLabel(String phase) => switch (phase) {
  'ping' => '正在测量延迟…',
  'download' => '下载速度',
  'upload' => '上传速度',
  'done' => '测试完成',
  _ => '',
};

/// The DNS servers the DNS tab offers, with what to call them.
const dnsServers = [
  ('system', '系统 DNS'),
  ('223.5.5.5', '阿里 DNS'),
  ('119.29.29.29', '腾讯 DNSPod'),
  ('114.114.114.114', '114DNS'),
  ('8.8.8.8', 'Google'),
  ('1.1.1.1', 'Cloudflare'),
  ('https://dns.alidns.com/resolve', '阿里 DoH'),
  ('https://dns.google/resolve', 'Google DoH'),
];

/// Whether a result came from the system resolver. It is asked for as
/// "system" and reported back under its Chinese name.
bool isSystemDns(String server) => server == 'system' || server == '系统';

/// The name of a DNS server the tab offers, or its address.
String dnsServerLabel(String server) => isSystemDns(server)
    ? dnsServers.first.$2
    : dnsServers
          .firstWhere(
            (entry) => entry.$1 == server,
            orElse: () => (server, server),
          )
          .$2;

/// Record types the DNS tab can ask for.
const dnsRecordTypes = ['A', 'AAAA', 'CNAME', 'MX', 'TXT', 'PTR', 'SRV'];

/// The service usually found on a port, when it is a famous one.
String portService(int port) => switch (port) {
  21 => 'FTP',
  22 => 'SSH',
  23 => 'Telnet',
  25 => 'SMTP',
  53 => 'DNS',
  80 => 'HTTP',
  110 => 'POP3',
  135 => 'RPC',
  139 => 'NetBIOS',
  143 => 'IMAP',
  443 => 'HTTPS',
  445 => 'SMB',
  587 => 'SMTP',
  993 => 'IMAPS',
  995 => 'POP3S',
  1433 => 'SQL Server',
  1723 => 'PPTP',
  1900 => 'SSDP',
  3306 => 'MySQL',
  3389 => '远程桌面',
  5000 => 'UPnP',
  5353 => 'mDNS',
  5432 => 'PostgreSQL',
  5900 => 'VNC',
  631 => 'IPP（打印）',
  6379 => 'Redis',
  7000 => 'AirPlay',
  7547 => 'TR-069',
  8000 => 'HTTP（备用）',
  8080 => 'HTTP（备用）',
  8443 => 'HTTPS（备用）',
  8888 => 'HTTP（备用）',
  9100 => '打印（JetDirect）',
  27017 => 'Steam',
  49152 => 'UPnP',
  _ => '',
};
