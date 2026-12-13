"""Summarize Kestrel frame diagnostics from an on-foot, FG-off test."""
import json
import re
import sys
from pathlib import Path

ROW = re.compile(
    r"frame=([\d.]+)ms .*?draws=(\d+) prep=([\d.]+)ms gpu-wait=([\d.]+)ms "
    r"input=(\d+) edges=(\d+) spike15=([01]) upload_us=(\d+) upload_bytes=(\d+)"
)


def summarize(text):
    groups = {}
    window = 0
    phase = "steady"
    for m in ROW.finditer(text):
        ms, draws, prep, wait, current, edges, spike, us, size = map(float, m.groups())
        current, edges = int(current), int(edges)
        if edges:
            sources = [label for mask, label in [(1, "mouse"), (2, "pad"), (4, "mapped")]
                       if edges & mask and not (mask == 4 and edges & 1)]
            phase = "mixed" if len(sources) != 1 else sources[0] + (" enter" if current & edges else " leave")
            window = 4
        if not window:
            phase = "held" if current else "idle"
        else:
            window -= 1
        g = groups.setdefault(phase, dict(frames=0, spikes=0, worst_ms=0, total_ms=0,
                                          peak_wait_ms=0, peak_prep_ms=0, peak_upload_us=0,
                                          peak_upload_bytes=0))
        g["frames"] += 1
        g["spikes"] += int(spike)
        g["total_ms"] += ms
        for key, value in [("worst_ms", ms), ("peak_wait_ms", wait), ("peak_prep_ms", prep),
                           ("peak_upload_us", us), ("peak_upload_bytes", size)]:
            g[key] = max(g[key], value)
    for group in groups.values():
        group["mean_ms"] = round(group.pop("total_ms") / group["frames"], 3)
    return groups


if __name__ == "__main__":
    print(json.dumps(summarize(Path(sys.argv[1]).read_text(errors="replace")), indent=2))
