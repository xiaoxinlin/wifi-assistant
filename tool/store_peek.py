"""Prints what the app's store.json remembers: settings, events, devices.

Development aid. The store holds device labels and presence lines only.
"""
import json
import os
import sys
from datetime import datetime

path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.environ["APPDATA"], "dev.xiaoxinlin", "WiFi 助手", "store.json"
)
data = json.load(open(path, encoding="utf-8"))
print("settings:", json.dumps(data.get("settings"), ensure_ascii=False))
events = data.get("events", [])
print("events:", len(events))
for event in events[-12:]:
    at = datetime.fromtimestamp(event["at_ms"] / 1000).strftime("%m-%d %H:%M:%S")
    print(f"  {at} {event['kind']:7} first={event['first_time']!s:5} {event['id']} {event['name']} {event['ipv4']}")
print("devices:", len(data.get("devices", {})))
for device in data.get("devices", {}).values():
    seen = device.get("last_seen_ms", 0)
    print(
        f"  {device['id']} {device.get('ipv4', '')} host={device.get('hostname')} "
        f"type={device.get('device_type')} last_seen={datetime.fromtimestamp(seen / 1000):%m-%d %H:%M:%S}"
    )
