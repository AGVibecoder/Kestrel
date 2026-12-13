#!/usr/bin/env python3
"""
Build and optionally publish the installer, Kestrel-Setup.exe, to GitHub (AGVibecoder/Kestrel).

Examples:
  # Build v1.1 locally without uploading:
  python tools/publish-github-release.py --version v1.1 --pack-only

  # Update existing release v1.1 asset on GitHub:
  python tools/publish-github-release.py --version v1.1 --pipeline-log play.log

  # Recompile a local portable x86-64-v3 test candidate:
  python tools/publish-github-release.py --version v1.1 --rebuild-engine --pack-only
"""
import argparse
import hashlib
import os
import shutil
import subprocess
import sys

from version_info import numeric_version, stamp

REPO_ROOT = r"D:\vilauncher\repos\kestrel-devbuild"
RUNTIME_SRC = r"D:\vilauncher\Kestrel v1.3.8"
LAUNCHER_BUILD_PS1 = os.path.join(REPO_ROOT, "launcher", "build.ps1")
LAUNCHER_OUT_EXE = os.path.join(REPO_ROOT, "launcher", "out", "Kestrel Launcher.exe")
PORTABLE_ENGINE_EXE = os.path.join(REPO_ROOT, "target-portable", "release", "larp.exe")
SETUP_ISS = os.path.join(REPO_ROOT, "tools", "kestrel-setup.iss")
STAGE_DIR = os.path.join(REPO_ROOT, "launcher", "out", "stage")
ISCC_EXE = r"E:\claude\InnoSetup\ISCC.exe"
DEFAULT_OUT_EXE = r"D:\vilauncher\Kestrel-Setup.exe"
GH_EXE = r"C:\Program Files\GitHub CLI\gh.EXE"
GH_REPO = "AGVibecoder/Kestrel"

RELEASE_NOTES = r"""### What's New in Kestrel v1.3
- **Kestrel Branding & Live Status in F1 and F2/F3 Overlays:** Both the **F1** settings menu (classic & modern looks) and the **F2** performance overlay (now also toggleable with **F3**) display **KESTREL**, the build version (`v1.3`), console profile, output & internal render resolutions, upscaler/mode, frame generation (`0 FG` / `FG Off` / `MVFG 2x`), Hor+, HDR, V-Sync, and RT status at the top.
- **No Frame Gen (100% Off) Kill-Switch:** Standalone toggle in **Settings → Graphics** and live in **F1** (`LARP_NO_FRAME_GEN=1` from Launcher skips loading all frame generation hooks, MVFG shaders, and HUDless capture completely — **0 generated frames, zero overhead**).
- **Full Ray Tracing & Volumetrics Menu + Master RT Toggle:** Dedicated **Ray tracing & volumetrics** section in **Settings → Graphics** with a master **Ray tracing** toggle (`On` allows RT; `Off` disables DXR/BVH ray tracing via `LARP_NO_RT=1` and automatically turns **Light RT & Volumetrics** off too), standalone **Light RT & Volumetrics** toggle (also live in **F1**), plus individual selectors for RT sun/local/distant/moving shadows, BVH quality, reflections, global illumination, and volumetrics.
- **Standalone High FPS World-Detail Toggle (`0.85` / `1.35`):** Toggle all 7 High FPS world-detail tweaks (`lod_scale=0.85`, `small_cull_threshold=1.35`, `grass_lod=0.75`, `tree_quality=medium`, `vehicle_lod_bias=0.5`, `vehicle_hd_count=1`, `particle_quality=medium`) on their own in **Settings → Performance** and live in **F1**, without touching your console, upscaler, or frame generation.
- **Fixed Spinning / Loading Mouse Cursor:** Handled `WM_SETCURSOR` cleanly in the game window procedure so Windows shows a normal stable arrow cursor (or hidden cursor when captured) instead of getting stuck in a spinning loading-cursor loop.
- **Recommended Preset Uncapped:** The **Recommended** preset now defaults to Frame rate cap **Off** (`240` engine ceiling) out of the box.

### Recommended Specs
- **CPU:** 8+ cores / 16+ threads with AVX2 (x86-64-v3)
- **RAM:** 32 GB (process uses ~14 GB working set / ~28 GB commit in-world)
- **GPU:** DirectX 12 SM 6.6 + hardware Ray Tracing (DXR)
- **VRAM:** 16 GB+ (~13–13.5 GB used at 3440x1440 Series X; 12 GB minimum at 1080p)
- **Storage:** NVMe SSD
- **Pagefile:** Keep your Windows pagefile **only on your fastest drive** (disable pagefiles on slower HDDs/SSDs). *Disclaimer: if your fastest drive isn't your Windows drive, disabling the pagefile on your Windows drive will disable Windows crash reports/dumps — change it back afterward.*
- **OS:** Windows 10 / 11 (64-bit; Windows 11 24H2 / WDDM 3.2 recommended on AMD for D3D12 GPU Upload Heaps)
- **Upscaling & Neural Rendering:** Supports **AMD FSR** (bundled), **NVIDIA DLSS** (bundled, untested), and **DLSS 5 Neural Rendering** (AMD via external `dlss5nr` runtime placed in `bin\dlss5nr`)
- **Frame Generation:** Recommended to use the built-in frame generator (MVFG, supports up to 4x with clean HUDless UI) instead of FSR frame gen; DLSS isn't tested yet.

### First-Launch Note
- On a **brand-new install** (empty shader cache), the pipeline counter starts smaller (~60k–80k) as the game boots and grows to **~180k total** once you load into the world and the full cache is built.
- Loading into the world for the very first time can occasionally trip Windows' default 2-second GPU timeout (`0x887A0006`) while compiling shaders live. **If you crash on your first launch, just run it again — it's completely fine.** Everything compiled up to that point is already saved in `cache\`, so the next launch loads right past it.

### Sidenote — Reduce Background Windows Defender Stutters
Running this in an **Administrator PowerShell** keeps Windows Defender fully active while capping scheduled scans to 30% CPU at low priority so background scans don't cause in-game stutters:
```powershell
Set-MpPreference -ScanAvgCPULoadFactor 30 -EnableLowCpuPriority $true
```

### Measured Base FPS (3440×1440, Xbox Series X profile, AMD FSR Quality — 2288×960 internal, no frame gen)
- **Waterfront Porch:** ~39 FPS avg / 39.0 median / 40.4 max (96% GPU-bound, 0 hitches)
- **Heavier scenes (Gas Mart / 13k–15k draws):** ~28–35 FPS base (+11% median FPS vs. unoptimized stock `larp` on the same scene, from our RDNA 3 barrier deduplication, draw fast-path, and copy-queue optimizations)
- **With Built-in MVFG Frame Generation:** ~78 FPS at **2x** (~56–70 FPS in heavier scenes) or ~150+ FPS at **4x** on top of those base numbers, with HUDless UI compositing keeping the HUD sharp.

At 1080p or 1440p (less GPU-bound than 3440×1440 ultrawide), base FPS will scale higher on equivalent hardware.

### Transferring Your Savefile
1. **Close the game** completely.
2. Find your old **`saves`** folder:
   - From another Kestrel / Leonida AMD / launcher install: `<old folder>\data\7952987A\saves\`
   - From standalone `larp` (no launcher): `%LOCALAPPDATA%\larp\7952987A\saves\` (or wherever `LARP_DATA_DIR` pointed)
3. Open your new Kestrel install folder (click **Install folder** in the bottom-left of Kestrel Launcher) and navigate to `data\7952987A\` (create the folders if you haven't launched once yet).
4. Back up or delete any existing `saves` folder there, then **copy your entire `saves` folder** (containing `0009000000000001\...`) into `data\7952987A\saves\`.
5. *(Optional)* Copy `data\7952987A\settings.ini` too if you want to keep your in-game F10 settings.
6. Launch the game — your save will load automatically."""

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
    launcher_out = os.path.dirname(LAUNCHER_OUT_EXE)
    for name in ("WebView2Loader.dll", "Microsoft.Web.WebView2.Core.dll", "Microsoft.Web.WebView2.Wpf.dll", "WebView2-LICENSE.txt", "WebView2-NOTICE.txt"):
        shutil.copy2(os.path.join(launcher_out, name), stage)
    shutil.copytree(os.path.join(launcher_out, "Player"), os.path.join(stage, "Player"))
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
        "ProductName": "Kestrel",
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
            "--title", f"Kestrel {version}",
            "--notes", RELEASE_NOTES,
        ])
        if r.returncode != 0:
            sys.exit(f"gh release create failed ({r.returncode})")

    print(f"Published: https://github.com/{GH_REPO}/releases/tag/{version}")


def main():
    ap = argparse.ArgumentParser(description="Build & publish Kestrel-Setup.exe to GitHub.")
    ap.add_argument("--version", required=True, help="Release tag, e.g. v1.0 or v1.1")
    ap.add_argument("--out", default=DEFAULT_OUT_EXE, help="Output installer path")
    ap.add_argument("--pack-only", action="store_true", help="Build locally without uploading to GitHub")
    ap.add_argument("--skip-launcher-build", action="store_true", help="Use existing launcher/out/Kestrel Launcher.exe")
    ap.add_argument("--rebuild-engine", action="store_true", help="Recompile portable x86-64-v3 kestrel.exe first")
    ap.add_argument("--pipeline-log", help="Completed gameplay log from the exact release engine")
    args = ap.parse_args()
    if not args.pack_only and not args.pipeline_log:
        ap.error("Public releases require --pipeline-log. Use --pack-only for local testing.")
    args.version = args.version.strip()

    if args.rebuild_engine:
        rebuild_portable_engine()
    if not args.pack_only:
        from pathlib import Path
        from pipeline_gate import verify
        verify(Path(args.pipeline_log).read_text(encoding="utf-8", errors="replace"), Path(PORTABLE_ENGINE_EXE))
    if not args.skip_launcher_build:
        rebuild_launcher(args.version)

    build_installer(args.version, args.out)

    if not args.pack_only:
        publish_github(args.version, args.out)


if __name__ == "__main__":
    main()
