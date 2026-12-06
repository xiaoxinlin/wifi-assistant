import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';

import '../platform/host_bridge.dart';
import '../src/rust/api/model.dart';
import '../src/rust/api/pick.dart';
import '../src/rust/api/transfer.dart';
import 'errors.dart';

enum TransferState { off, starting, on }

/// A file that is moving right now.
@immutable
class TransferJob {
  const TransferJob({
    required this.name,
    required this.direction,
    required this.bytes,
    required this.total,
  });

  final String name;
  final TransferDirection direction;

  /// Bytes moved so far, and the file's size (`BigInt.zero` when unknown).
  final BigInt bytes;
  final BigInt total;

  TransferJob copyWith({BigInt? bytes, BigInt? total}) => TransferJob(
    name: name,
    direction: direction,
    bytes: bytes ?? this.bytes,
    total: total ?? this.total,
  );

  /// 0..1, or `null` while the size is unknown.
  double? get progress =>
      total > BigInt.zero ? (bytes / total).clamp(0.0, 1.0) : null;
}

/// A file that finished moving, or stopped.
@immutable
class TransferRecord {
  const TransferRecord({
    required this.name,
    required this.direction,
    required this.failed,
    required this.bytes,
  });

  final String name;
  final TransferDirection direction;
  final bool failed;
  final BigInt bytes;
}

/// How the host hands files over: the dialogs of the core on Windows, the
/// system's pickers through the platform layer on Android. A missing
/// [chooseFolder] or [reveal] means the platform has no such thing.
class TransferFiles {
  const TransferFiles({
    this.chooseFiles,
    this.chooseFolder,
    this.reveal,
    this.publish,
  });

  /// Asks for files to offer; empty when nothing was picked.
  final Future<List<String>> Function()? chooseFiles;

  /// Asks for the folder received files go to; `null` when nothing was
  /// picked.
  final Future<String?> Function()? chooseFolder;

  /// Shows a folder in the platform's file manager.
  final Future<void> Function(String path)? reveal;

  /// Puts a received file where the user finds it, and says where. Only
  /// platforms whose receive folder is out of sight have one.
  final Future<String?> Function(String name)? publish;
}

/// Drives LAN file sharing: what is offered, the link the other devices
/// open, and what moves.
///
/// Files picked while sharing is off wait in a tray and go out the moment
/// it is switched on; picked while on, they are offered at once.
class TransferController extends ChangeNotifier {
  TransferController({
    Future<Directory?> Function()? downloadsDirectory,
    TransferFiles? files,
  }) : _downloadsDirectory = downloadsDirectory ?? getDownloadsDirectory,
       _files =
           files ??
           TransferFiles(
             chooseFiles: pickFiles,
             chooseFolder: pickFolder,
             reveal: (path) => revealFolder(path: path),
           );

  final Future<Directory?> Function() _downloadsDirectory;
  final TransferFiles _files;

  /// The controller as the platform behind `bridge` needs it. Windows has
  /// the core's own dialogs and the Downloads folder. Android's pickers are
  /// the system's, received files land in a folder of the app's own, and
  /// the host then puts them into Downloads for the user to find.
  factory TransferController.forPlatform(HostBridge bridge) => bridge.isAndroid
      ? TransferController(
          downloadsDirectory: bridge.downloadsDirectory,
          files: TransferFiles(
            chooseFiles: bridge.pickFiles,
            publish: bridge.publishDownload,
          ),
        )
      : TransferController();

  /// True while the files the user picked are being read in.
  bool _picking = false;

  TransferState _state = TransferState.off;
  String? _error;
  TransferInfo? _info;

  /// Where uploads are saved; empty until known.
  String _receiveDir = '';

  /// Files picked while off, by path.
  final Map<String, TransferFile> _tray = {};

  /// In progress by name; finished, newest last.
  final Map<String, TransferJob> _jobs = {};
  final List<TransferRecord> _records = [];

  /// Text left for the page, and text the other side sent; oldest first.
  final List<String> _shared = [];
  final List<String> _notes = [];

  /// How many finished transfers, or pieces of text, are kept.
  static const recordLimit = 50;

  /// Where each finished upload ended up, by name, when the host moved it
  /// out of the receive folder.
  final Map<String, String> _placed = {};

  StreamSubscription<TransferEvent>? _events;

  TransferState get state => _state;
  bool get isOn => _state == TransferState.on;
  String? get error => _error;

  /// The link the other devices open, while sharing.
  String? get url => _info?.url;

  /// What is offered (or waiting to be).
  List<TransferFile> get files =>
      List.unmodifiable(_info?.files ?? _tray.values);

  /// Their total size.
  BigInt get totalSize =>
      files.fold(BigInt.zero, (sum, file) => sum + file.size);

  String get receiveDir => _receiveDir;

  /// Whether a folder can be chosen for received files at all.
  bool get canChooseReceiveDir => _files.chooseFolder != null;

  /// True while picked files are being read in; large ones take a moment.
  bool get isPicking => _picking;

  /// Whether the page can open the receive folder in a file manager.
  bool get canRevealReceiveDir => _files.reveal != null;

  /// Whether received files are handed to the platform, into the place it
  /// keeps downloads; the receive folder is then only the way-station.
  bool get savesToDownloads => _files.publish != null;

  /// Where a received file was put for the user to find; `null` while it is
  /// only in [receiveDir].
  String? savedTo(String name) => _placed[name];

  /// In progress, in the order they began.
  List<TransferJob> get jobs => List.unmodifiable(_jobs.values);

  List<TransferRecord> get records => List.unmodifiable(_records.reversed);

  /// Starts following what moves, and picks up a share that is already on.
  Future<void> load() async {
    _events = transferEvents().listen(
      _onEvent,
      onError: (Object error) => _fail(describeError(error)),
    );
    try {
      _receiveDir = (await _downloadsDirectory())?.path ?? '';
    } catch (_) {
      // The user is asked for a folder when starting.
    }
    try {
      _info = await transferInfo();
      if (_info case final info?) {
        _state = TransferState.on;
        _receiveDir = info.receiveDir;
        // What the other side sent before this was looked at.
        _notes
          ..clear()
          ..addAll(await transferTexts());
      }
    } catch (e) {
      _fail(describeError(e));
    }
    notifyListeners();
  }

  /// Text left for the page, oldest first, while sharing.
  List<String> get sharedTexts => List.unmodifiable(_shared);

  /// Text the other side sent, oldest first, while sharing.
  List<String> get notes => List.unmodifiable(_notes);

  /// Leaves a piece of text for the other side to copy off its page.
  /// `false` when it repeated the piece just before it.
  Future<bool> addText(String text) async {
    if (!isOn) return false;
    try {
      final added = await transferAddText(text: text);
      if (added) {
        _shared.add(text.trim());
        if (_shared.length > recordLimit) _shared.removeAt(0);
      }
      notifyListeners();
      return added;
    } catch (e) {
      _fail(describeError(e));
      return false;
    }
  }

  /// Lets the user pick files to offer.
  Future<void> addFiles() async {
    final choose = _files.chooseFiles;
    if (choose == null) return;
    _picking = true;
    notifyListeners();
    final List<String> picked;
    try {
      picked = await choose();
    } catch (e) {
      _fail(describeError(e));
      return;
    } finally {
      _picking = false;
      notifyListeners();
    }
    if (picked.isEmpty) return;
    if (_state == TransferState.on) {
      try {
        final result = await transferAdd(files: picked);
        final info = _info;
        if (info != null) {
          _info = TransferInfo(
            url: info.url,
            receiveDir: info.receiveDir,
            files: [...info.files, ...result.added],
          );
        }
        _error = result.rejected.isEmpty ? null : result.rejected.first;
      } catch (e) {
        _fail(describeError(e));
        return;
      }
    } else {
      var next = _tray.values.length;
      for (final path in picked) {
        if (_tray.containsKey(path)) continue;
        int size;
        try {
          size = await File(path).length();
        } catch (_) {
          // What cannot be read is reported by the core when sharing starts.
          size = 0;
        }
        _tray[path] = TransferFile(
          id: ++next,
          path: path,
          name: fileNameOf(path),
          size: BigInt.from(size),
        );
      }
    }
    notifyListeners();
  }

  /// Stops offering a file.
  Future<void> remove(TransferFile file) async {
    if (_state == TransferState.on) {
      try {
        await transferRemove(id: file.id);
      } catch (e) {
        _fail(describeError(e));
        return;
      }
      final info = _info;
      if (info != null) {
        _info = TransferInfo(
          url: info.url,
          receiveDir: info.receiveDir,
          files: [
            for (final f in info.files)
              if (f.id != file.id) f,
          ],
        );
      }
    } else {
      _tray.remove(file.path);
    }
    notifyListeners();
  }

  /// Lets the user choose where uploads are saved.
  Future<void> chooseReceiveDir() async {
    final choose = _files.chooseFolder;
    if (choose == null) return;
    final String? picked;
    try {
      picked = await choose();
      if (picked != null && _state == TransferState.on) {
        await transferSetReceiveDir(path: picked);
      }
    } catch (e) {
      _fail(describeError(e));
      return;
    }
    if (picked == null) return;
    _receiveDir = picked;
    notifyListeners();
  }

  /// Starts sharing from `host`, this machine's address on the LAN.
  Future<void> start(String host) async {
    if (_state != TransferState.off || host.isEmpty) return;
    _state = TransferState.starting;
    _error = null;
    notifyListeners();
    try {
      _info = await transferStart(
        host: host,
        receiveDir: _receiveDir,
        files: [for (final f in _tray.values) f.path],
      );
      _tray.clear();
      _state = TransferState.on;
    } catch (e) {
      _state = TransferState.off;
      _fail(describeError(e));
      return;
    }
    notifyListeners();
  }

  /// Stops sharing: the link stops working at once.
  Future<void> stop() async {
    if (_state == TransferState.off) return;
    try {
      await transferStop();
    } catch (e) {
      _fail(describeError(e));
    }
    _info = null;
    _state = TransferState.off;
    _jobs.clear();
    _shared.clear();
    _notes.clear();
    _placed.clear();
    notifyListeners();
  }

  /// Shows the receive folder in the file manager.
  Future<void> revealReceiveDir() async {
    final reveal = _files.reveal;
    if (reveal == null) return;
    try {
      await reveal(_receiveDir);
    } catch (e) {
      _fail(describeError(e));
    }
  }

  /// Asks the host to put a file that arrived where the user finds it. When
  /// it does, the record says where; when not, the file is still where the
  /// receive folder is.
  Future<void> _publish(String name) async {
    final publish = _files.publish;
    if (publish == null) return;
    try {
      final where = await publish(name);
      if (where != null) {
        _placed[name] = where;
        notifyListeners();
      }
    } catch (_) {
      // Still in the receive folder, which the page names.
    }
  }

  void dismissError() {
    if (_error == null) return;
    _error = null;
    notifyListeners();
  }

  void _onEvent(TransferEvent event) {
    // A failure with no name is the server itself giving up.
    if (event.name.isEmpty && event.kind == TransferKind.failed) {
      _info = null;
      _state = TransferState.off;
      _jobs.clear();
      _shared.clear();
      _notes.clear();
      _error = '互传已停止，网络可能断开了';
      notifyListeners();
      return;
    }
    switch (event.kind) {
      case TransferKind.note:
        _notes.add(event.name);
        if (_notes.length > recordLimit) _notes.removeAt(0);
      case TransferKind.started:
        _jobs[event.name] = TransferJob(
          name: event.name,
          direction: event.direction,
          bytes: event.bytes,
          total: event.total,
        );
      case TransferKind.progress:
        final job = _jobs[event.name];
        if (job != null) {
          // An upload's size is unknown until it says so.
          _jobs[event.name] = job.copyWith(
            bytes: event.bytes,
            total: event.total > BigInt.zero ? event.total : job.total,
          );
        }
      case TransferKind.done || TransferKind.failed:
        _jobs.remove(event.name);
        if (event.kind == TransferKind.done &&
            event.direction == TransferDirection.receive) {
          unawaited(_publish(event.name));
        }
        _records.add(
          TransferRecord(
            name: event.name,
            direction: event.direction,
            failed: event.kind == TransferKind.failed,
            bytes: event.bytes,
          ),
        );
        if (_records.length > recordLimit) _records.removeAt(0);
    }
    notifyListeners();
  }

  void _fail(String message) {
    _error = message;
    if (_state == TransferState.starting) _state = TransferState.off;
    notifyListeners();
  }

  @override
  void dispose() {
    unawaited(_events?.cancel());
    super.dispose();
  }
}

/// The last part of a path, whichever separator it uses.
String fileNameOf(String path) {
  final parts = path.split(RegExp(r'[\\/]'));
  return parts.isEmpty || parts.last.isEmpty ? path : parts.last;
}
