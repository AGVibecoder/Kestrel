#!/usr/bin/env python3
"""
Build and optionally publish the installer, Kestrel-Devbuild-Setup.exe, to GitHub (AGVibecoder/Kestrel).

Examples:
  # Build v1.0 locally without uploading:
  python tools/publish-github-release.py --version v1.0 --pack-only

  # Update existing release v1.0 asset on GitHub:
  python tools/publish-github-release.py --version v1.0

  # Publish a brand-new release v1.1 (rebuilds launcher, builds installer, creates GitHub release):
  python tools/publish-github-release.py --version v1.1

  # Also recompile portable x86-64-v3 kestrel.exe before publishing v1.1:
  python tools/publish-github-release.py --version v1.1 --rebuild-engine
"""
import argparse
import hashlib
import os
import shutil
import subprocess
import sys

from version_info import numeric_version, stamp

REPO_ROOT = r"D:\vilauncher\repos\kestrel-devbuild"
RUNTIME_SRC = r"D:\vilauncher\Kestrel Devbuild"
LAUNCHER_BUILD_PS1 = os.path.join(REPO_ROOT, "launcher", "build.ps1")
LAUNCHER_OUT_EXE = os.path.join(REPO_ROOT, "launcher", "out", "Kestrel Launcher.exe")
PORTABLE_ENGINE_EXE = os.path.join(REPO_ROOT, "target-portable", "release", "larp.exe")
SETUP_ISS = os.path.join(REPO_ROOT, "tools", "kestrel-setup.iss")
STAGE_DIR = os.path.join(REPO_ROOT, "launcher", "out", "stage")
ISCC_EXE = r"E:\claude\InnoSetup\ISCC.exe"
DEFAULT_OUT_EXE = r"D:\vilauncher\Kestrel-Devbuild-Setup.exe"
GH_EXE = r"C:\Program Files\GitHub CLI\gh.EXE"
GH_REPO = "AGVibecoder/Kestrel"

RELEASE_NOTES = """### Recommended Specs
- **CPU:** 8+ cores / 16+ threads with AVX2 (x86-64-v3)
- **RAM:** 32 GB (process uses ~14 GB working set / ~28 GB commit in-world)
- **GPU:** DirectX 12 SM 6.6 + hardware Ray Tracing (DXR)
- **VRAM:** 16 GB+ (~13–13.5 GB used at 3440x1440 Series X; 12 GB minimum at 1080p)
- **Storage:** NVMe SSD
- **Pagefile:** Keep your Windows pagefile **only on your fastest drive** (disable pagefiles on slower HDDs/SSDs). *Disclaimer: if your fastest drive isn't your Windows drive, disabling the pagefile on your Windows drive will disable Windows crash reports/dumps — change it back afterward.*
- **OS:** Windows 10 / 11 (64-bit)
- **Upscaling & Neural Rendering:** Supports **AMD FSR** (bundled), **NVIDIA DLSS** (bundled, untested), and **DLSS 5 Neural Rendering** (AMD via external `dlss5nr` runtime placed in `bin\\dlss5nr`)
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

BIN_FILES = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"]
BIN_FOLDERS = ["D3D12", "dlss", "fsr", "shader-replace"]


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


def rebuild_launcher(version: str):
    print("[2/4] Building Kestrel Launcher.exe...")
    r = subprocess.run(
        ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", LAUNCHER_BUILD_PS1,
         "-Version", numeric_version(version)],
        capture_output=True, text=True
    )
    if r.returncode != 0:
        print(r.stdout)
        print(r.stderr)
        sys.exit(f"Launcher build failed with exit code {r.returncode}")
    if not os.path.isfile(LAUNCHER_OUT_EXE):
        sys.exit(f"Expected launcher missing: {LAUNCHER_OUT_EXE}")


def stage_files(version: str, stage: str):
    """Copies what the installer ships into `stage`. Only the files listed here are shipped."""
    for path, hint in ((LAUNCHER_OUT_EXE, ""), (PORTABLE_ENGINE_EXE, " (pass --rebuild-engine)")):
        if not os.path.isfile(path):
            sys.exit(f"Missing: {path}{hint}")

    bin_src, bin_dst = os.path.join(RUNTIME_SRC, "bin"), os.path.join(stage, "bin")
    os.makedirs(bin_dst)
    shutil.copy2(LAUNCHER_OUT_EXE, os.path.join(stage, "Kestrel Launcher.exe"))
    for name in TOP_LEVEL_RUNTIME_FILES:
        shutil.copy2(os.path.join(RUNTIME_SRC, name), stage)
    for name in BIN_FILES:
        shutil.copy2(os.path.join(bin_src, name), bin_dst)
    for name in BIN_FOLDERS:
        shutil.copytree(os.path.join(bin_src, name), os.path.join(bin_dst, name))
    with open(os.path.join(stage, ".kestrel-version"), "w", encoding="utf-8", newline="\n") as f:
        f.write(version + "\n")

    engine = os.path.join(bin_dst, "kestrel.exe")
    shutil.copy2(PORTABLE_ENGINE_EXE, engine)
    numeric = numeric_version(version)
    stamp(engine, numeric, {
        "CompanyName": "AGVibecoder",
        "FileDescription": "Kestrel compatibility layer",
        "FileVersion": numeric,
        "InternalName": "kestrel",
        "LegalCopyright": "GPL-3.0-or-later. Based on VIctory and its community fork.",
        "OriginalFilename": "kestrel.exe",
        "ProductName": "Kestrel Devbuild",
        "ProductVersion": version,
    })


def build_installer(version: str, out_exe: str):
    print(f"[3/4] Building {out_exe} (version={version})...")
    if not os.path.isfile(ISCC_EXE):
        sys.exit(f"Missing Inno Setup compiler: {ISCC_EXE}")
    out_dir, out_name = os.path.split(os.path.abspath(out_exe))
    stage = STAGE_DIR
    shutil.rmtree(stage, ignore_errors=True)
    try:
        stage_files(version, stage)
        r = subprocess.run([
            ISCC_EXE, "/Qp",
            f"/DStage={stage}", f"/DTag={version}", f"/DNumVersion={numeric_version(version)}",
            f"/DOutDir={out_dir}", f"/DOutName={os.path.splitext(out_name)[0]}",
            SETUP_ISS,
        ])
        if r.returncode != 0:
            sys.exit(f"Inno Setup failed with exit code {r.returncode}")
    finally:
        shutil.rmtree(stage, ignore_errors=True)
    with open(out_exe, "rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    print(f"Built {out_exe} ({os.path.getsize(out_exe)/1048576:.1f} MB)\nSHA-256: {digest}")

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
    ap = argparse.ArgumentParser(description="Build & publish Kestrel-Devbuild-Setup.exe to GitHub.")
    ap.add_argument("--version", required=True, help="Release tag, e.g. v1.0 or v1.1")
    ap.add_argument("--out", default=DEFAULT_OUT_EXE, help="Output installer path")
    ap.add_argument("--pack-only", action="store_true", help="Build locally without uploading to GitHub")
    ap.add_argument("--skip-launcher-build", action="store_true", help="Use existing launcher/out/Kestrel Launcher.exe")
    ap.add_argument("--rebuild-engine", action="store_true", help="Recompile portable x86-64-v3 kestrel.exe first")
    args = ap.parse_args()
    args.version = args.version.strip()

    if args.rebuild_engine:
        rebuild_portable_engine()
    if not args.skip_launcher_build:
        rebuild_launcher(args.version)

    build_installer(args.version, args.out)

    if not args.pack_only:
        publish_github(args.version, args.out)


if __name__ == "__main__":
    main()
