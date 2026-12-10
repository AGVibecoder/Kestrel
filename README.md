# Kestrel

High-performance Xbox Series X translation runtime and desktop launcher with AMD RDNA 1–4 stability fixes, HUDless MVFG frame generation, and customizable graphics presets.

---

## Before You Play — Important Things to Keep in Mind

- **No Game Files Included:** `Kestrel-Setup.exe` contains only the Kestrel launcher and engine/runtime files. You must provide your own game files.
- **First-Launch Pipeline Compilation & Possible `0x887A0006` Crash:**
  - On a brand-new install (empty shader cache), Kestrel pre-compiles ~60k–80k pipelines at startup and grows to ~160k–180k total once you load into the world so gameplay runs without shader-compilation hitches.
  - Compiling shaders live for the very first time can occasionally trip Windows' default 2-second GPU timeout (`0x887A0006`). **If it crashes on your first launch, simply run it again** — everything compiled up to that point is already saved in `cache\`, so the next launch loads right past it.
- **Upgrading from `v1.3.6` or an Earlier `v1.3.8` Build:**
  - Delete your existing `<Kestrel folder>\cache\pipelines` directory **once** before launching so stale pipeline blobs from earlier builds are rebuilt cleanly for your GPU. Your saves (`data\7952987A\saves\`), `settings.ini`, and custom `presets\` are preserved.
- **Pagefile & High Memory Usage:**
  - The process uses ~14 GB RAM working set (~28 GB commit in-world) and ~12–13.5 GB VRAM. Keep your Windows pagefile **only on your fastest NVMe SSD** and disable pagefiles on slower HDDs/SSDs. *(Disclaimer: if your fastest drive is not your Windows drive, disabling the pagefile on your Windows drive disables Windows crash dumps — change it back afterward if needed.)*
- **Reduce Background Windows Defender Stutters (Optional):**
  - Running this in an Administrator PowerShell keeps Windows Defender fully active while capping scheduled scans to 30% CPU at low priority so background scans don't cause in-game stutters:
    ```powershell
    Set-MpPreference -ScanAvgCPULoadFactor 30 -EnableLowCpuPriority $true
    ```

---

## Recommended Specs

- **CPU:** 8+ cores / 16+ threads with AVX2 (`x86-64-v3`)
- **RAM:** 16+ GB (32 GB recommended for heavy in-world scenes)
- **GPU:** DirectX 12 SM 6.6 + hardware Ray Tracing (DXR)
- **VRAM:** 12+ GB at 1080p (16 GB+ recommended at 3440×1440 / 4K)
- **Storage:** NVMe SSD
- **OS:** Windows 10 / 11 (64-bit; Windows 11 24H2 / WDDM 3.2 recommended on AMD for D3D12 GPU Upload Heaps)
- **Upscaling & Frame Generation:** Bundled AMD FSR, NVIDIA DLSS, optional external `bin\dlss5nr`, and built-in HUDless MVFG (2x–4x)

---

## Transferring Your Savefile

1. Close the game completely.
2. Locate your old saves folder:
   - **From another Kestrel / Leonida install:** `<old folder>\data\7952987A\saves\`
   - **From standalone `larp` (no launcher):** `%LOCALAPPDATA%\larp\7952987A\saves\` (or wherever `LARP_DATA_DIR` pointed)
3. Open **Settings → Game** (or click **Import savefile** in the launcher sidebar) to import automatically with timestamped backup (`saves.backup-<timestamp>`), or copy `saves\` (and optional `settings.ini`) manually into `<Kestrel folder>\data\7952987A\`.
4. Launch the game — your save loads automatically.

---

## Features & Version History (Developer & User Reference)

Below is a complete breakdown of everything built and shipped across Kestrel releases so other projects and forks can inspect or reuse individual components.

### `v1.0` — Initial Kestrel Engine & Launcher Release
- **WPF Desktop Launcher (`launcher/Launcher.cs`):** Full GUI launcher for configuring console profile, resolution, upscaler, frame generation, ray tracing, presets, and shader cache pre-building without editing `.ini` files or environment variables manually.
- **Single-File Self-Extracting Installer (`launcher/build-installer.ps1` & `Installer.cs`):** Bundles the WPF launcher, `kestrel.exe`, VC++ runtimes, `D3D12`, `shader-replace`, `fsr`, and `dlss` into a standalone `Kestrel-Setup.exe`.
- **Zero-Hitch Startup Pipeline Pre-Compilation (`LARP_PIPELINE_KEEP_ALL`):** Compiles queued pipelines across background worker threads before gameplay draws execute while feeding the title's watchdog, eliminating in-game shader-compilation hitches (`0 hitches` in Waterfront Porch).
- **GPU CPU-Overhead Optimizations (`crates/larp-gpu`):**
  - Copy-upload batching & coalescing (`LARP_OPT_COPY_BATCH`).
  - Command-list reset/recycle fast path (`LARP_OPT_LIST_REUSE`).
  - Descriptor view mirror fast path (`LARP_OPT_VIEW_MIRROR`).
  - Non-blocking `release_held` + bounded COM reaper (`LARP_OPT_RELEASE_HELD`).
  - Deferred coalesced fed-heap SDMA uploads (`LARP_OPT_HEAP_COALESCE`, `LARP_OPT_HEAP_COALESCE_GAP=4096`).
  - Dirty-chunk diffing for GPU-read-only buffer uploads (`LARP_OPT_BUFOBJ_DIFF`).
  - Fast heap table cache (`LARP_FAST_HEAP_TABLES`).
- **Upscaling & Neural Rendering Support:** Bundled AMD FSR (`4.1.2` / `3.1.6` / `2.3.4`), NVIDIA DLSS hooks, and external `bin\dlss5nr` runtime support.

### `v1.1` — AMD RDNA 1–4 Stability, HUDless MVFG & First-Run Setup
- **AMD RDNA 1 / 2 / 3 / 4 Hardware Detection (`amdgen`):** Accurate PCI device ID classification and AMD driver version logging in `play.log`.
- **RDNA 4 (RX 9060 / 9070) Mesh Shader Crash Workaround:** Automatically skips crashing mesh shader `06a8af4c912176a2` on RDNA 4 GPUs while leaving RDNA 3 / NVIDIA untouched (overridable via `LARP_AMD_LEAVE_OUT`).
- **AMD Quad-Kill Pixel Shader Translation & Auto-Learning (`LARP_NO_LIVE_QUADS`):** Safely translates the 5 confirmed AMD `0x887A0006` quad-kill pixel shaders (`35dff73759428365`, `43fc2af1f70920f1`, `59b1ba494f18c894`, `b37565055f2f7d3b`, `c10e7d95d8266d2a`) and persists newly encountered offending pixel shaders to `no-live-quads-learned.txt`.
- **HUDless MVFG Frame Generation (2x–4x):** Identifies the scene-composite pipeline (`89f4093036398691` / `b30b0ce52e51bc0c`), generates interpolated frames before UI compositing, and composites the HUD/minimap/text unmoved over every generated frame.
- **First-Run Guided Setup & Presets:** Interactive onboarding flow (**Recommended AMD**, **High FPS**, and **Tinker in-game** unlocking all F10 live settings), uncapped FPS defaults, and live internal upscaler render-resolution readouts in the UI.
- **In-Launcher GitHub Self-Updater:** Built-in release check and update installer targeting `AGVibecoder/Kestrel` (`Kestrel-Setup.exe`).

### `v1.2` — Custom Named Presets & Built-In Savefile Importer
- **Custom Named Presets (`presets\<name>.ini`):** Save, load, and delete combined launcher + in-game `settings.ini` profiles directly from Settings → Display / Graphics / Performance, preserved across launcher updates.
- **Built-In Savefile Importer & Guide:** Auto-detects saves from other Kestrel/Leonida installs (`<dir>\data\7952987A\saves\`) or standalone `larp` (`%LOCALAPPDATA%\larp\7952987A\saves\`), creates timestamped backups (`saves.backup-<timestamp>`), and optionally imports `settings.ini`.

### `v1.3` — Live Overlays, Frame-Gen Kill-Switch, Full RT Menu & Cursor Fix
- **F1 & F2 / F3 Live Status Headers:** Displays `KESTREL`, version tag, console profile, output/internal resolutions, upscaler/mode, frame generation state (`0 FG` / `FG Off` / `MVFG 2x`), Hor+, HDR, V-Sync, and RT status at the top of both F1 (classic & modern) and F2/F3 overlays.
- **No Frame Gen (100% Off) Kill-Switch (`LARP_NO_FRAME_GEN=1`):** Completely skips loading frame-generation hooks, MVFG shaders, and HUDless capture for zero overhead when frame gen is disabled.
- **Dedicated Ray Tracing & Volumetrics Controls (`LARP_NO_RT=1`):** Master Ray Tracing toggle (automatically disables DXR/BVH + Light RT & Volumetrics when Off), standalone Light RT & Volumetrics toggle (also live in F1), and granular controls for RT sun/local/distant/moving shadows, BVH quality, reflections, global illumination, and volumetrics.
- **Standalone High FPS World-Detail Toggle:** Live F1 and launcher toggle applying all 7 world-detail optimizations (`lod_scale=0.85`, `small_cull_threshold=1.35`, `grass_lod=0.75`, `tree_quality=medium`, `vehicle_lod_bias=0.5`, `vehicle_hd_count=1`, `particle_quality=medium`) independently of resolution, upscaler, or frame generation.
- **Windows Cursor Loop Fix (`WM_SETCURSOR`):** Properly handles `WM_SETCURSOR` in the game window procedure so the Windows cursor stays a clean arrow (or hidden when captured) instead of spinning indefinitely.

### `v1.3.5` — High-FPS Engine Baseline & Streamlined Launcher Status
- **Proven GPU Optimization Set:** Standardizes on the stable copy-batching, command-list reuse, view-mirror, bounded COM reaper, heap-coalescing, buffer-diffing, and fast heap table optimizations alongside AMD `amdxc64` breakable-glass prepass crash workarounds (`cad3ecfdcdcf2a7d`, `c44d456efa392666`, `7c211406742534b3`, `45085b01e7d5df28`, `172d48ae3eaae23d`, `decc0096116eda8a`, `a607c07b0b5ec3d2`, `5719d91b18ebbaf3`, `1359414a20b4d2e0`, `634c4ccb899b5dc1`, `cfa3e580d1e9b7dd`, `359a2b2b47e5556a`, `d63ea63c1dde50d1`).
- **Streamlined Live Overlay & Preset Defaults:** Concise F1/F2 live status bar, Ultrawide Hor+ and uncapped FPS defaults on Recommended/High FPS presets, built-in savefile transfer with automatic backup, and top-right **Check for Updates**.

### `v1.3.8` — Cross-CPU Portability & RDNA 2 / 3 / 4 Crash Resolution
- **Portable `x86-64` Release Compilation (`.cargo/config.toml`):** Removed `-C target-cpu=native` so compiled binaries run across all user CPUs without AVX-512/host-ISA `0xC0000005` crashes.
- **Safe `perf_flags` Defaults (`crates/larp-gpu/src/perf_flags.rs`):** Keeps all 7 proven `v1.3.5` optimizations enabled by default while gating newer speculative fast-paths (`LARP_OPT_DRAW_FAST`, `LARP_OPT_BARRIER_DEDUP`, `LARP_OPT_EARLY_COPY`, `LARP_OPT_PRE_COPY`) behind opt-in env flags (`=1`), resolving `0x887A0005` descriptor heap page faults and `0xC0000005` access violations on RDNA 2 (RX 6000), RDNA 3 (RX 7000), and RDNA 4 (RX 9000) hardware.
- **Clean Release Packaging (`launcher/build-installer.ps1`):** Pulls directly from `target\release\larp.exe`, strips devbuild labels (`v1.3.8 · Release build`), and excludes local `cache\`, `logs\`, and `data\` folders from `Kestrel-Setup.exe`.
