import 'package:material_ui/material_ui.dart';

/// Keeps a tab's state (scroll position, expanded rows, typed text) while
/// another tab is shown.
class TabKeepAlive extends StatefulWidget {
  const TabKeepAlive({super.key, required this.child});

  final Widget child;

  @override
  State<TabKeepAlive> createState() => _KeepAliveState();
}

class _KeepAliveState extends State<TabKeepAlive>
    with AutomaticKeepAliveClientMixin {
  @override
  bool get wantKeepAlive => true;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return widget.child;
  }
}
