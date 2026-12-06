import 'package:flutter/foundation.dart';

import '../platform/wifi_source.dart';
import '../src/rust/api/model.dart';
import '../src/rust/api/pick.dart';
import '../src/rust/api/qr.dart';
import '../src/rust/api/wifi.dart';
import 'errors.dart';

/// Reads Wi-Fi QR codes out of pictures and the clipboard, joins the network
/// one names, and writes the code for a network of the user's own.
class QrController extends ChangeNotifier {
  QrController({
    this.onJoined,
    WifiSource? source,
    Future<String?> Function()? choosePicture,
  }) : _source = source ?? const RustWifiSource(),
       _pickImage = choosePicture ?? pickImage;

  final WifiSource _source;
  final Future<String?> Function() _pickImage;

  /// Runs once a join succeeded: the connection and the saved profiles have
  /// changed.
  final Future<void> Function()? onJoined;

  List<QrReading> _readings = const [];

  /// Null once the last read found nothing; see [readError].
  bool _reading = false;
  String? _readError;

  /// The code a join is about, while it runs and once it is over; the join
  /// of that code ended well when [joined] is set.
  WifiQr? _target;
  bool _joining = false;
  String? _joinError;
  String? _joined;

  /// Every code of the last read; empty while none was read or none was
  /// found.
  List<QrReading> get readings => _readings;

  bool get isReading => _reading;

  /// Why the last read found nothing, until the next one.
  String? get readError => _readError;

  WifiQr? get target => _target;
  bool get isJoining => _joining;

  /// Why the last join failed, until the next one.
  String? get joinError => _joinError;

  /// The network that was joined last, once it is connected.
  String? get joined => _joined;

  /// Asks for a picture and reads every code in it. Nothing happens when the
  /// dialog is closed without a pick.
  Future<void> readPicture() async {
    final String? picked;
    try {
      picked = await _pickImage();
    } catch (e) {
      _readFailed(describeError(e));
      return;
    }
    final path = picked;
    if (path == null) return;
    await _read(() => qrRead(path: path), '这张图片里没有二维码');
  }

  /// Reads every code in the picture on the clipboard.
  Future<void> readClipboard() => _read(qrReadClipboard, '剪贴板里没有带二维码的图片');

  Future<void> _read(
    Future<List<QrReading>> Function() read,
    String nothingFound,
  ) async {
    _reading = true;
    _readError = null;
    _readings = const [];
    _target = null;
    _joinError = null;
    _joined = null;
    notifyListeners();
    try {
      _readings = await read();
      if (_readings.isEmpty) _readError = nothingFound;
    } catch (e) {
      _readFailed(describeError(e));
      return;
    }
    _reading = false;
    notifyListeners();
  }

  void _readFailed(String message) {
    _readings = const [];
    _readError = message;
    _reading = false;
    notifyListeners();
  }

  /// Joins the network a `WIFI:` code names. The key of an open network is
  /// whatever its code happened to carry, so it is left out.
  Future<void> join(WifiQr wifi) async {
    if (_joining) return;
    _joining = true;
    _target = wifi;
    _joinError = null;
    _joined = null;
    notifyListeners();
    try {
      await _source.join(
        ssid: wifi.ssid,
        password: wifi.auth.toLowerCase() == 'nopass' ? '' : wifi.password,
        hidden: wifi.hidden,
      );
      _joined = wifi.ssid;
    } catch (e) {
      _joinError = describeError(e);
    }
    _joining = false;
    notifyListeners();
    if (_joined != null) await onJoined?.call();
  }

  /// The `WIFI:` text to encode for a network of the user's own. Throws,
  /// saying what is wrong with the pair.
  Future<String> payload({
    required String ssid,
    required String password,
    required bool hidden,
  }) => wifiQrPayload(ssid: ssid, password: password, hidden: hidden);
}
