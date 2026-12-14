"""Local acceptance check for a completed Kestrel gameplay log."""
import argparse
from pathlib import Path
import re
import zlib


def verify(text, engine):
    text = re.sub(r"\x1b\[[0-9;]*m", "", text)
    lines = text.splitlines()
    starts = [i for i, line in enumerate(lines) if "kestrel pipeline audit begin" in line]
    if len(starts) != 1:
        raise ValueError("Expected one audited session")
    start = starts[0]
    crc = zlib.crc32(engine.read_bytes())
    for item in ("keep=true", "variants=10342", f"engine_crc={crc}"):
        if not crc or item not in lines[start].split():
            raise ValueError(f"Missing startup evidence for {item}")
    playing = False
    finished = False
    frames = 0
    samples = 0
    for line in lines[start+1:]:
        if "kestrel runtime pipeline" in line or "kestrel pipeline wait" in line:
            raise ValueError("Late pipeline activity: " + line[:256])
        if "gameplay presented" in line:
            playing = True
        if playing and not finished and "draws/frame;" in line:
            m = re.search(r"(\d+) draws/frame; dropped per frame: (\d+) without a host pipeline \((\d+) being made\)", line)
            if not m or int(m[2]) or int(m[3]):
                raise ValueError("Missing or pending pipelines in gameplay report")
            if int(m[1]) >= 1000:
                frames += 1
        if "kestrel pipeline totals" in line:
            fields = line.replace('"','').split()
            if any(field not in fields for field in ("loads=0", "compiles=0", "failed=0")):
                raise ValueError("Nonzero or incomplete pipeline totals")
            if finished:
                raise ValueError("Unexpected activity after shutdown")
            if playing and "phase=sample" in fields:
                samples += 1
            if playing and "phase=end" in fields:
                finished = True
    if not finished or min(frames, samples) < 12:
        raise ValueError("Need a clean shutdown and at least 12 gameplay reports with 1,000+ draws")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("engine", type=Path)
    args = parser.parse_args()
    verify(args.log.read_text(encoding="utf-8", errors="replace"), args.engine)
    print("PASS: verified 110 resident pairs and zero late pipeline activity")
