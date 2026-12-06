import '../core/transfer_controller.dart';
import '../src/rust/api/model.dart';

/// "723 B", "1.5 MB", "3 GB".
String fileSizeLabel(num bytes) {
  if (bytes < 1024) return '$bytes B';
  const units = ['KB', 'MB', 'GB', 'TB'];
  var value = bytes.toDouble();
  var unit = -1;
  do {
    value /= 1024;
    unit++;
  } while (value >= 1024 && unit < units.length - 1);
  // One decimal at most, and none for a whole number.
  final number = value.toStringAsFixed(1);
  return '${number.endsWith('.0') ? number.substring(0, number.length - 2) : number} ${units[unit]}';
}

/// How far along a transfer is, in words: "45%", or what has arrived so far
/// when the size is not known.
String jobProgressLabel(TransferJob job) {
  final done = fileSizeLabel(job.bytes.toInt());
  final progress = job.progress;
  if (progress == null) return done;
  final percent = (progress * 100).round();
  return totalLabel(job) == done
      ? done
      : '$done / ${totalLabel(job)} · $percent%';
}

String totalLabel(TransferJob job) => fileSizeLabel(job.total.toInt());

/// "正在发送 a.txt", "正在接收 照片.jpg".
String jobLabel(TransferJob job) => job.direction == TransferDirection.send
    ? '正在发送 ${job.name}'
    : '正在接收 ${job.name}';

/// What came of a transfer: "已发送 a.txt", "接收失败 b.jpg".
String recordLabel(TransferRecord record) =>
    switch ((record.direction, record.failed)) {
      (TransferDirection.send, false) => '已发送 ${record.name}',
      (TransferDirection.send, true) => '发送中断 ${record.name}',
      (TransferDirection.receive, false) => '已接收 ${record.name}',
      (TransferDirection.receive, true) => '接收失败 ${record.name}',
    };
