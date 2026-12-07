#!/usr/bin/env python3
"""
Pack and optionally publish Kestrel-Devbuild-Portable.exe to GitHub (AGVibecoder/Kestrel).

Examples:
  # Pack v1.0 locally without uploading:
  python tools/publish-github-release.py --version v1.0 --pack-only

  # Update existing release v1.0 asset on GitHub:
  python tools/publish-github-release.py --version v1.0

  # Publish a brand-new release v1.1 (rebuilds launcher, packs exe, creates GitHub release):
  python tools/publish-github-release.py --version v1.1

  # Also recompile portable x86-64-v3 kestrel.exe before publishing v1.1:
  python tools/publish-github-release.py --version v1.1 --rebuild-engine
"""
import argparse
import os
import struct
import subprocess
import sys
import time
import zlib

REPO_ROOT = r"D:\vilauncher\repos\kestrel-devbuild"
RUNTIME_SRC = r"D:\vilauncher\Kestrel Devbuild"
LAUNCHER_BUILD_PS1 = os.path.join(REPO_ROOT, "launcher", "build.ps1")
LAUNCHER_OUT_EXE = os.path.join(REPO_ROOT, "launcher", "out", "Kestrel Launcher.exe")
PORTABLE_ENGINE_EXE = os.path.join(REPO_ROOT, "target-portable", "release", "larp.exe")
SFX_STUB_EXE = os.path.join(REPO_ROOT, "tools", "kestrel-sfx", "kestrel-sfx.exe")
DEFAULT_OUT_EXE = r"D:\vilauncher\Kestrel-Devbuild-Portable.exe"
GH_EXE = r"C:\Program Files\GitHub CLI\gh.EXE"
GH_REPO = "AGVibecoder/Kestrel"

MAGIC = b"KSTLSFX1"

RELEASE_NOTES = """### Recommended Specs
- **CPU:** 8+ cores / 16+ threads with AVX2 (x86-64-v3)
- **RAM:** 32 GB (process uses ~14 GB working set / ~28 GB commit in-world)
- **GPU:** DirectX 12 SM 6.6 + hardware Ray Tracing (DXR)
- **VRAM:** 16 GB+ (~13–13.5 GB used at 3440x1440 Series X; 12 GB minimum at 1080p)
- **Storage:** NVMe SSD
- **Pagefile:** Keep your Windows pagefile **only on your fastest drive** (disable pagefiles on slower HDDs/SSDs). *Disclaimer: if your fastest drive isn't your Windows drive, disabling the pagefile on your Windows drive will disable Windows crash reports/dumps — change it back afterward.*
- **OS:** Windows 10 / 11 (64-bit)
- **Frame Generation:** Recommended to use the built-in frame generator (supports up to 4x) instead of FSR frame gen; DLSS isn't tested yet.

### Measured Base FPS (3440×1440, Xbox Series X profile, no frame gen)
- **Waterfront Porch:** ~39 FPS avg / 39.0 median / 40.4 max (96% GPU-bound, 0 hitches)
- **Heavier scenes (Gas Mart / 13k–15k draws):** ~28–35 FPS base (+11% median FPS over baseline)

At 1080p or 1440p (less GPU-bound than 3440×1440 ultrawide), base FPS will scale higher on equivalent hardware."""

TOP_LEVEL_RUNTIME_FILES = [
    "LICENSE.txt",
    "NOTICE.txt",
    "controls.example.ini",
    "launcher.ico",
]

BIN_SKIP_EXACT = {
    "kestrel.exe",
    "kestrel.exe.baseline",
    "kestrel.exe.championship",
}

SKIP_SUFFIXES = (".pdb", ".bak", ".baseline", ".championship", ".log", ".tmp")


def rebuild_portable_engine():
    print("[1/4] Rebuilding portable x86-64-v3 engine (fat LTO)...")
    env = os.environ.copy()
    env["RUSTFLAGS"] = "-C target-cpu=x86-64-v3"
    env["CARGO_TARGET_DIR"] = os.path.join(REPO_ROOT, "target-portable")
    env["CARGO_HOME"] = r"E:\claude\rust\cargo"
    env["RUSTUP_HOME"] = r"E:\claude\rust\rustup"
    env["PATH"] = r"E:\claude\rust\cargo\bin;" + env.get("PATH", "")
    r = subprocess.run(["cargo", "build", "--release"], cwd=REPO_ROOT, env=env)
    if r.returncode != 0:
        sys.exit(f"Engine build failed with exit code {r.returncode}")


def rebuild_launcher():
    print("[2/4] Building Kestrel Launcher.exe...")
    r = subprocess.run(
        ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", LAUNCHER_BUILD_PS1],
        capture_output=True, text=True
    )
    if r.returncode != 0:
        print(r.stdout)
        print(r.stderr)
        sys.exit(f"Launcher build failed with exit code {r.returncode}")
    if not os.path.isfile(LAUNCHER_OUT_EXE):
        sys.exit(f"Expected launcher missing: {LAUNCHER_OUT_EXE}")


def collect_entries(version: str):
    """Returns list of (rel_posix_path, bytes_or_filepath)."""
    entries = []

    if not os.path.isfile(LAUNCHER_OUT_EXE):
        sys.exit(f"Missing built launcher: {LAUNCHER_OUT_EXE}")
    if not os.path.isfile(PORTABLE_ENGINE_EXE):
        sys.exit(f"Missing portable engine: {PORTABLE_ENGINE_EXE} (pass --rebuild-engine)")

    entries.append(("Kestrel Launcher.exe", LAUNCHER_OUT_EXE))
    entries.append((".kestrel-version", (version.strip() + "\n").encode("utf-8")))

    for name in TOP_LEVEL_RUNTIME_FILES:
        src = os.path.join(RUNTIME_SRC, name)
        if os.path.isfile(src):
            entries.append((name, src))

    entries.append(("bin/kestrel.exe", PORTABLE_ENGINE_EXE))

    bin_root = os.path.join(RUNTIME_SRC, "bin")
    for root, dirs, files in os.walk(bin_root):
        dirs.sort()
        files.sort()
        for fname in files:
            low = fname.lower()
            if low in BIN_SKIP_EXACT or low.endswith(SKIP_SUFFIXES):
                continue
            full = os.path.join(root, fname)
            rel = os.path.relpath(full, RUNTIME_SRC).replace("\\", "/")
            entries.append((rel, full))

    entries.sort(key=lambda item: item[0].lower())
    return entries


def pack_sfx(version: str, out_exe: str, level: int = 6):
    print(f"[3/4] Packing {out_exe} (version={version})...")
    if not os.path.isfile(SFX_STUB_EXE):
        sys.exit(f"Missing SFX stub: {SFX_STUB_EXE}")

    with open(SFX_STUB_EXE, "rb") as f:
        stub = f.read()

    entries = collect_entries(version)
    build_id = int(time.time())

    tmp_out = out_exe + ".tmp"
    total_raw = 0
    total_comp = 0

    with open(tmp_out, "wb") as out:
        out.write(stub)
        payload_offset = out.tell()
        out.write(struct.pack("<I", len(entries)))

        for rel, src in entries:
            if isinstance(src, bytes):
                raw = src
            else:
                with open(src, "rb") as f:
                    raw = f.read()
            comp = zlib.compress(raw, level) if raw else b""
            rel_b = rel.encode("utf-8")
            out.write(struct.pack("<H", len(rel_b)))
            out.write(rel_b)
            out.write(struct.pack("<II", len(comp), len(raw)))
            if comp:
                out.write(comp)
            total_raw += len(raw)
            total_comp += len(comp)

        payload_len = out.tell() - payload_offset
        out.write(struct.pack("<QQQ", payload_offset, payload_len, build_id))
        out.write(MAGIC)

    os.replace(tmp_out, out_exe)
    final_size = os.path.getsize(out_exe)
    print(
        f"Packed {len(entries)} files | raw={total_raw/1048576:.2f} MB | "
        f"exe={final_size/1048576:.2f} MB | build_id={build_id:016x}"
    )
    return entries, build_id


def publish_github(version: str, out_exe: str):
    print(f"[4/4] Publishing {version} to github.com/{GH_REPO}...")
    check = subprocess.run(
        [GH_EXE, "release", "view", version, "-R", GH_REPO],
        capture_output=True, text=True
    )
    if check.returncode == 0:
        print(f"Release {version} already exists — updating asset with --clobber...")
        r = subprocess.run(
            [GH_EXE, "release", "upload", version, out_exe, "-R", GH_REPO, "--clobber"]
        )
        if r.returncode != 0:
            sys.exit(f"gh release upload failed ({r.returncode})")
    else:
        print(f"Creating new release {version}...")
        r = subprocess.run([
            GH_EXE, "release", "create", version, out_exe,
            "-R", GH_REPO,
            "--title", version,
            "--notes", RELEASE_NOTES,
        ])
        if r.returncode != 0:
            sys.exit(f"gh release create failed ({r.returncode})")

    print(f"Published: https://github.com/{GH_REPO}/releases/tag/{version}")


def main():
    ap = argparse.ArgumentParser(description="Pack & publish Kestrel-Devbuild-Portable.exe to GitHub.")
    ap.add_argument("--version", required=True, help="Release tag, e.g. v1.0 or v1.1")
    ap.add_argument("--out", default=DEFAULT_OUT_EXE, help="Output portable exe path")
    ap.add_argument("--pack-only", action="store_true", help="Pack locally without uploading to GitHub")
    ap.add_argument("--skip-launcher-build", action="store_true", help="Use existing launcher/out/Kestrel Launcher.exe")
    ap.add_argument("--rebuild-engine", action="store_true", help="Recompile portable x86-64-v3 kestrel.exe first")
    args = ap.parse_args()

    if args.rebuild_engine:
        rebuild_portable_engine()
    if not args.skip_launcher_build:
        rebuild_launcher()

    pack_sfx(args.version, args.out)

    if not args.pack_only:
        publish_github(args.version, args.out)


if __name__ == "__main__":
    main()
