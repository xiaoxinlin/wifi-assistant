import 'package:flutter_test/flutter_test.dart';
import 'package:wifi_assistant/core/transfer_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/ui/transfer_format.dart';

void main() {
  TransferJob job(
    int bytes,
    int total, {
    TransferDirection to = TransferDirection.send,
  }) => TransferJob(
    name: 'a.txt',
    direction: to,
    bytes: BigInt.from(bytes),
    total: BigInt.from(total),
  );

  group('transfer formatting', () {
    test('sizes read the short way', () {
      expect(fileSizeLabel(0), '0 B');
      expect(fileSizeLabel(723), '723 B');
      expect(fileSizeLabel(1024), '1 KB');
      expect(fileSizeLabel(1536), '1.5 KB');
      expect(fileSizeLabel(999 * 1024), '999 KB');
      expect(fileSizeLabel(10 * 1024 * 1024), '10 MB');
      expect(fileSizeLabel(10.5 * 1024 * 1024), '10.5 MB');
      expect(fileSizeLabel(3 * 1024 * 1024 * 1024), '3 GB');
    });

    test('progress says how far along a file is', () {
      expect(jobProgressLabel(job(0, 100)), '0 B / 100 B · 0%');
      expect(jobProgressLabel(job(45, 100)), '45 B / 100 B · 45%');
      expect(jobProgressLabel(job(512, 1024)), '512 B / 1 KB · 50%');
      expect(jobProgressLabel(job(100, 100)), '100 B', reason: 'done');
    });

    test('a file of unknown size says what has arrived', () {
      expect(job(40, 0).progress, isNull);
      expect(jobProgressLabel(job(40, 0)), '40 B');
    });

    test('jobs and records say which way a file moved', () {
      expect(jobLabel(job(0, 0)), '正在发送 a.txt');
      expect(jobLabel(job(0, 0, to: TransferDirection.receive)), '正在接收 a.txt');

      TransferRecord record(TransferDirection to, bool failed) =>
          TransferRecord(
            name: 'a.txt',
            direction: to,
            failed: failed,
            bytes: BigInt.zero,
          );
      expect(recordLabel(record(TransferDirection.send, false)), '已发送 a.txt');
      expect(recordLabel(record(TransferDirection.send, true)), '发送中断 a.txt');
      expect(
        recordLabel(record(TransferDirection.receive, false)),
        '已接收 a.txt',
      );
      expect(
        recordLabel(record(TransferDirection.receive, true)),
        '接收失败 a.txt',
      );
    });

    test('the name is the last part of any path', () {
      expect(fileNameOf(r'C:\Users\me\照片.jpg'), '照片.jpg');
      expect(fileNameOf('/home/me/a.txt'), 'a.txt');
      expect(fileNameOf('a.txt'), 'a.txt');
    });
  });
}
