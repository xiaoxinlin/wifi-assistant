import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:wifi_assistant/core/transfer_controller.dart';
import 'package:wifi_assistant/src/rust/api/model.dart';
import 'package:wifi_assistant/src/rust/frb_generated.dart';

import 'support/fake_api.dart';

void main() {
  setUp(RustLib.dispose);

  late Directory dir;
  setUp(() async {
    dir = await Directory.systemTemp.createTemp('share');
  });
  tearDown(() => dir.delete(recursive: true));

  Future<(FakeApi, TransferController)> loaded(FakeApi fake) async {
    RustLib.initMock(api: fake);
    final share = TransferController(downloadsDirectory: () async => dir);
    addTearDown(share.dispose);
    await share.load();
    return (fake, share);
  }

  /// A file of `size` bytes in the receive folder.
  Future<File> fileOf(String name, int size) async {
    final file = File('${dir.path}${Platform.pathSeparator}$name');
    await file.writeAsBytes(List.filled(size, 0));
    return file;
  }

  /// An idle controller and the fake core, as `loaded` hands them back.
  Future<(FakeApi, TransferController)> off() => loaded(FakeApi());

  /// A controller whose share is on, with `a.txt` offered.
  Future<(FakeApi, TransferController)> on() async {
    final a = await fileOf('a.txt', 5);
    final (fake, share) = await loaded(FakeApi()..pickedFiles = [a.path]);
    await share.addFiles();
    await share.start('192.168.1.8');
    return (fake, share);
  }

  group('TransferController', () {
    test(
      'files picked while off wait in the tray and go out when sharing starts',
      () async {
        final a = await fileOf('a.txt', 5);
        final (fake, share) = await loaded(
          FakeApi()..pickedFiles = [a.path, a.path],
        );

        await share.addFiles();
        expect(share.state, TransferState.off);
        expect(share.files.single.path, a.path, reason: 'picked once');
        expect(share.files.single.name, 'a.txt');
        expect(share.files.single.size, BigInt.from(5));
        expect(share.totalSize, BigInt.from(5));
        expect(fake.calls, isNot(contains('transfer-add')));

        await share.start('192.168.1.8');
        expect(share.isOn, isTrue);
        expect(fake.toolArgs['transfer-start'], {
          'host': '192.168.1.8',
          'receiveDir': dir.path,
          'files': [a.path],
        });
        expect(share.url, 'http://192.168.1.8:8321/s/0123456789abcdef');
      },
    );

    test('a file that cannot be read is still listed', () async {
      final (fake, share) = await loaded(
        FakeApi()..pickedFiles = [r'Z:\gone\a.txt'],
      );

      await share.addFiles();
      expect(share.files.single.name, 'a.txt');
      expect(share.files.single.size, BigInt.zero);
    });

    test(
      'a share that is already on is picked up with the texts both sides left',
      () async {
        final fake = FakeApi()
          ..transfer = TransferInfo(
            url: 'http://192.168.1.8:8321/s/0123456789abcdef',
            receiveDir: r'D:\收',
            files: [
              TransferFile(
                id: 1,
                path: r'D:\收\b.jpg',
                name: 'b.jpg',
                size: BigInt.from(2048),
              ),
            ],
          )
          ..transferNotes.addAll(['手机发来的']);
        final (fake2, share) = await loaded(fake);

        expect(share.isOn, isTrue);
        expect(share.url, 'http://192.168.1.8:8321/s/0123456789abcdef');
        expect(share.receiveDir, r'D:\收');
        expect(share.files.single.name, 'b.jpg');
        expect(share.notes, ['手机发来的']);
        expect(
          fake2.calls,
          containsAllInOrder([
            'transfer-events',
            'transfer-info',
            'transfer-texts',
          ]),
        );
      },
    );

    test('a start that fails says why', () async {
      final (fake, share) = await off();
      fake.transferError = '无法监听 192.168.1.8:8321';

      await share.start('192.168.1.8');
      expect(share.state, TransferState.off);
      expect(share.error, '无法监听 192.168.1.8:8321');
      expect(share.url, isNull);
    });

    test('nothing starts without an address to serve on', () async {
      final (fake, share) = await off();

      await share.start('');
      expect(share.state, TransferState.off);
      expect(fake.calls, isNot(contains('transfer-start')));
    });

    test('files are added and dropped while sharing', () async {
      final b = await fileOf('b.jpg', 2048);
      final (fake, share) = await on();
      fake.pickedFiles = [b.path];

      await share.addFiles();
      expect(fake.calls, contains('transfer-add'));
      expect(share.files.map((f) => f.name), ['a.txt', 'b.jpg']);
      expect(share.totalSize, BigInt.from(6), reason: 'as the core reports');

      await share.remove(share.files.last);
      expect(fake.calls, contains('transfer-remove'));
      expect(share.files.map((f) => f.name), ['a.txt']);
    });

    test('a picked file can be dropped from the tray too', () async {
      final (fake, share) = await off();
      final a = await fileOf('a.txt', 5);
      fake.pickedFiles = [a.path];
      await share.addFiles();

      await share.remove(share.files.single);
      expect(share.files, isEmpty);
      expect(fake.calls, isNot(contains('transfer-remove')));
    });

    test('a file is followed from start to finish', () async {
      final (fake, share) = await on();

      fake.emitTool(
        'transfer-events',
        transferOf(TransferKind.started, 'a.txt', total: 100),
      );
      await pumpEventQueue();
      expect(share.jobs.single.direction, TransferDirection.send);
      expect(share.jobs.single.progress, 0);

      fake.emitTool(
        'transfer-events',
        transferOf(TransferKind.progress, 'a.txt', bytes: 40),
      );
      await pumpEventQueue();
      expect(share.jobs.single.bytes, BigInt.from(40));
      expect(share.jobs.single.progress, 0.4);

      fake.emitTool(
        'transfer-events',
        transferOf(
          TransferKind.done,
          'a.txt',
          direction: TransferDirection.receive,
          bytes: 100,
          total: 100,
        ),
      );
      await pumpEventQueue();
      expect(share.jobs, isEmpty);
      expect(share.records.single.name, 'a.txt');
      expect(share.records.single.direction, TransferDirection.receive);
      expect(share.records.single.failed, isFalse);
    });

    test('an upload whose size is unknown keeps its progress blank', () async {
      final (fake, share) = await on();

      fake.emitTool(
        'transfer-events',
        transferOf(TransferKind.started, 'c.mp4'),
      );
      fake.emitTool(
        'transfer-events',
        transferOf(TransferKind.progress, 'c.mp4', bytes: 300),
      );
      await pumpEventQueue();
      expect(share.jobs.single.progress, isNull);
      expect(share.jobs.single.bytes, BigInt.from(300));

      fake.emitTool(
        'transfer-events',
        transferOf(TransferKind.progress, 'c.mp4', bytes: 600, total: 3000),
      );
      await pumpEventQueue();
      expect(share.jobs.single.total, BigInt.from(3000));
    });

    test('a transfer that breaks off is remembered as failed', () async {
      final (fake, share) = await on();

      fake.emitTool(
        'transfer-events',
        transferOf(TransferKind.failed, 'a.txt', bytes: 12),
      );
      await pumpEventQueue();
      expect(share.jobs, isEmpty);
      expect(share.records.single.failed, isTrue);
      expect(share.records.single.bytes, BigInt.from(12));
    });

    test('the server giving up turns the share off and says so', () async {
      final (fake, share) = await on();

      fake.emitTool('transfer-events', transferOf(TransferKind.failed, ''));
      await pumpEventQueue();
      expect(share.state, TransferState.off);
      expect(share.error, '互传已停止，网络可能断开了');
      expect(share.url, isNull);
    });

    test('text goes both ways', () async {
      final (fake, share) = await on();

      expect(await share.addText('  https://example.com  '), isTrue);
      expect(share.sharedTexts, ['https://example.com']);
      expect(fake.transferShared, ['https://example.com']);

      expect(
        await share.addText('https://example.com'),
        isFalse,
        reason: 'the same piece twice in a row goes out once',
      );
      expect(share.sharedTexts, hasLength(1));
      expect(share.error, isNull);

      fake.emitTool('transfer-events', noteOf('验证码 246810'));
      await pumpEventQueue();
      expect(share.notes, ['验证码 246810']);
      expect(share.jobs, isEmpty, reason: 'text is not a file');
      expect(share.records, isEmpty);
    });

    test('text goes nowhere while the share is off', () async {
      final (fake, share) = await off();

      expect(await share.addText('hello'), isFalse);
      expect(share.sharedTexts, isEmpty);
      expect(fake.calls, isNot(contains('transfer-add-text')));
    });

    test('stop ends the share and forgets the texts', () async {
      final (fake, share) = await on();
      await share.addText('hello');
      fake.emitTool('transfer-events', noteOf('来自手机'));
      await pumpEventQueue();

      await share.stop();
      expect(share.state, TransferState.off);
      expect(share.url, isNull);
      expect(share.sharedTexts, isEmpty);
      expect(share.notes, isEmpty);
      expect(fake.calls.last, 'transfer-stop');
      // Off already: the core is not asked again.
      await share.stop();
      expect(fake.calls.where((c) => c == 'transfer-stop'), hasLength(1));
    });

    test(
      'the receive folder can be changed, before and while sharing',
      () async {
        final (fake, share) = await off();
        expect(share.receiveDir, dir.path);

        fake.pickedFolder = r'E:\收';
        await share.chooseReceiveDir();
        expect(share.receiveDir, r'E:\收');
        expect(fake.calls, isNot(contains('transfer-set-receive-dir')));

        fake.pickedFolder = null;
        await share.chooseReceiveDir();
        expect(
          share.receiveDir,
          r'E:\收',
          reason: 'a cancelled pick changes nothing',
        );

        await share.start('192.168.1.8');
        fake.pickedFolder = r'F:\收';
        await share.chooseReceiveDir();
        expect(share.receiveDir, r'F:\收');
        expect(fake.calls, contains('transfer-set-receive-dir'));
        expect(fake.transfer?.receiveDir, r'F:\收');
      },
    );

    test('a failure to read the share is reported, not thrown', () async {
      final fake = FakeApi()..toolErrors['transfer-events'] = '互传服务已退出';
      final (_, share) = await loaded(fake);

      expect(share.state, TransferState.off);
      expect(share.error, '互传服务已退出');
      expect(share.receiveDir, dir.path);
    });
  });
}
