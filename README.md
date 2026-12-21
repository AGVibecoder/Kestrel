# Kestrel

**[Try KXR 1.1](https://github.com/AGVibecoder/KXR/releases/tag/v1.1)** · [KXR source](https://github.com/AGVibecoder/KXR) · [Download classic Kestrel 3.7.2](https://github.com/AGVibecoder/Kestrel/releases/tag/v3.7.2)

## Kestrel 3.7.5 · Optional KXR setup

KXR brings Kestrel’s pipeline preparation to the Ryuki runtime with variable frame generation and selectable storage. **KXR 1.1 is a prerelease.** You can try it alongside your current Kestrel installation.

If your Kestrel launcher checks this repository for updates, choose **Update to v3.7.5**. The update opens a choice. **Keep Kestrel** exits without downloading KXR. **Download KXR** fetches the 1.1 installer from its own repository and checks its SHA-256. Select **Open KXR Setup** to continue. Keep the separate KXR folder and select your game folder on first launch. Import saves only if you want to.

The update leaves your Kestrel version, settings, saves and cache in place. Your old launcher may offer the update again. If it has no update button, use the direct link above. KXR checks its own stable releases for future updates.

For the small update program and build instructions see [kxr-offer](kxr-offer/).

## Earlier Kestrel releases

## What changed in 3.6

Kestrel 3.6 ships the GPU.11 renderer. It reuses validated resource lists, looks up descriptor offsets by slot and avoids repeated pipeline checks and buffer references on indirect draws. These changes target CPU work in scenes with many draw calls.

**GPU memory** starts on. Use the switch beside **Check for updates** before launching the game. If you see instability or graphical issues, close the game, switch GPU memory off and try the same scene again. Your choice is saved.

- The renderer batches texture work after the world appears and tracks changes to buffer ranges to reduce repeat uploads.
- The CPU-visible VRAM pool requires an AMD adapter reporting at least 19 GiB of local memory and D3D12 GPU upload heap support. It can write eligible geometry directly into VRAM within the memory budget. Other configurations use the existing upload path for that work. System RAM and VRAM remain separate.
- The launcher still checks GitHub for updates. GPU.11 in diagnostic messages identifies the renderer revision.

The GPU.11 renderer suite passed 132 tests with 13 skipped. The paired gameplay comparison is pending. No measured FPS improvement or cross-GPU stability result is claimed.

## Kestrel Preset

Select **Kestrel Preset** in Setup or Settings and confirm your display resolution. It uses **OptiScaler (XeSS input) Balanced**, sharpening **1**, **3x frame generation (built-in MVFG)** and **Keep the HUD sharp** on. Balanced renders at about 58% of each output dimension before upscaling. Existing settings are preserved on upgrade. Reselect the preset to apply the change. To keep full resolution, choose Native for Upscaler quality.

## Earlier changes in 3.5

- The renderer reuses unchanged heap range metadata and scratch storage while refreshing buffer contents. Set `KESTREL_HEAP_SNAPSHOT=0` to disable the snapshot cache for comparison.
- A background worker processes asynchronous saves. Periodic diagnostics use a bounded queue and can drop messages during overload. These changes aim to reduce long frames. City driving performance remains unverified.
- Pipeline preload includes additional mesh variants. Previously unseen combinations can still require work during gameplay.
- The loading overlay can be hidden and reopened. Setup includes save transfer and ultrawide HUD controls. The launcher requests High process priority for the Kestrel game.
- **Builds** remembers supported downloads. Use Link folder for an existing vendor installation or Connect update source for an older import. Confirm the vendor and installed version before checking for updates.
- Close the other build before updating. An update replaces the selected build folder. The previous folder remains alongside it for rollback. Back up saves separately before testing. Rollback restores the earlier save snapshot. New progress stays in the swapped-out copy.
- Updates carry over data, recognized settings and explicitly compatible caches. Custom launchers and mods may remain only in the backup. Unlink removes the library entry and leaves the external installation in place.
- **Settings → Display → Ultrawide HUD** offers centered, screen edges and custom positioning with radar scale and bottom margin. Restart the game after changing these. The experimental radar adjustment targets ultrawide gameplay. Health bar placement is unverified. Full-width pause and map screens are outside this build.

## 3.1 baseline

Kestrel is a Windows launcher and Xbox Series translation runtime for users with their own game files. This release focuses on AMD Radeon systems.

**[Download classic Kestrel 3.7.2](https://github.com/AGVibecoder/Kestrel/releases/download/v3.7.2/Kestrel-Setup.exe)** · [Release history](https://github.com/AGVibecoder/Kestrel/releases) · [Credits](CREDITS.md)

## New in 3.1

Open **Settings → Graphics → Upscaler**, select a mode and restart the game. Existing profiles keep their current upscaler and frame generation settings.

- **Intel XeSS** is included. Native runs at your chosen resolution with XeSS anti-aliasing. Quality renders at about 67% per dimension. For these new modes, Set in game defaults to Quality. Choose Off · 1:1 for native rendering without this pass.
- **OptiScaler** uses XeSS input and starts with XeSS output. Its runtime and all 164 replacement shader files are installed separately. Imported builds and regular Play use their own paths. The overlay identifies the input. Frame generation remains a separate Kestrel setting.
- **Pipeline preload** now prepares 110 known graphics state pairs, up from 59. Three previously late cached loads moved to startup in a six-scene test. New states can still compile during play. A separate XeSS Native run recorded 13 post-startup compiles and zero cached loads.
- **Dynamic weather recovery** is an optional Graphics toggle for supported game builds. It attempts to restore weather progression when a script leaves it stuck. It starts off, requires a restart and does not force rain. Natural rain remains unverified.
- **Compatibility**. Keep AMD FSR installed for fallback. The new options use existing frame generation controls. XeSS frame generation and the separate neural rendering package are excluded. Test results are hardware-specific. Direct XeSS Native rendered at 2560×1440 on the test PC. OptiScaler passed a Direct3D 12 dispatch test. Full gameplay coverage across GPUs remains unverified.

## Getting started

Fresh installations open **Easy Setup** with **Recommended** selected. Choose the game folder, check your resolution and select **Finish setup**. Returning players go straight to Play after completing setup. To try the new defaults, open **Setup → Easy → Recommended**.

There are a lot of settings in 3.1. Start with a preset and adjust resolution, frame generation and upscaling to suit your PC. I’ll keep tuning these settings and plan to release GPU-specific presets for at least the **AMD RDNA 3 family**. Those presets are still in development.

| Setting | Recommended starting point |
|---|---|
| Resolution | Match your display |
| Frame generation | Off for responsive controls |
| Upscaler | AMD FSR, Native quality, sharpening 1 |
| Frame rate | Cap off, Desired FPS 60 |
| Graphics | Series X, lighter shadows and volumetrics, low reflections, default textures |
| Pipelines | Compile All, High threads |

For more FPS, try FSR Quality or a lower resolution. With GPU headroom, try 3840×2160 on a 1920×1080 display or 5120×2160 on a 2560×1080 ultrawide. Doubling each dimension renders four times as many pixels. In **Settings → Graphics**, select **Upscaler Off · 1:1** or **Game preset · 67%** to choose **Game TAA**. It starts off and applies on next launch. For native resolution without temporal anti-aliasing, use **Off · 1:1** with **Game TAA Off**. FSR Native uses its own anti-aliasing.

## Changes since 2.1.1

- **Launcher**. Easy and Advanced setup, a preset card at the top, custom presets in Advanced, independent width and height resizing, and a visible Report issue button on the main screen. The music panel keeps its space during playback changes.
- **Display and controls**. Separate Desired FPS and FPS cap controls, HDR brightness controls, 3840×1200 support and automatic Hor+. F1 limits editing to unlocked live settings. Mouse side-button and trigger bindings have been corrected.
- **Pipeline preparation**. Cache validation, memory-pressure controls during preload and 110 additional graphics states with their quad-mask variants. The game waits for queued work before gameplay. Unseen states can still need work later. Diagnostics now separate driver loads, uncached calls and waits.
- **Rendering and stability**. Updates to buffer views, FP16 interpolation, upload and staging reuse, texture readbacks, storage cancellation and GPU memory handling. Alias sharing stays disabled. Optional diagnostics help correlate input transitions and streaming pressure with long frames.

## Recommended PC specs

| Component | Recommended for Kestrel 3.1 |
|---|---|
| CPU | 8 cores / 16 threads or more, with AVX2 support |
| Graphics card | AMD Radeon RDNA 2 or newer with DirectX 12, Shader Model 6.6 and hardware ray tracing (DXR) |
| Video memory (VRAM) | 12 GB or more for 1080p · 16 GB or more for 3440 × 1440 or 4K |
| System memory (RAM) | 32 GB, especially for busy scenes |
| Storage | NVMe SSD with space for your game files and shader cache |
| Operating system | Windows 11 64-bit recommended. Windows 10 64-bit is also an installer target. |
| Graphics driver | Current AMD Radeon driver for your GPU |

These are recommended hardware targets. Minimum specs and performance at each resolution have not been verified across all Radeon models.

## First launch

1. Close older instances and run the installer in a writable folder. Keep a backup of existing saves before changing versions.
2. Select your unpacked game folder or `game_scarlett_master.exe`. No game files, personal paths, saves or learned caches are included.
3. Check **Resolution** and choose **Finish setup**, then **Play**. Kestrel selects the primary display resolution when it matches a listed size. Choose **Advanced** to see all settings.
4. Let the initial shader and pipeline preparation finish. Cache creation can take several minutes. Some game states can still require more work later.

<details>
<summary>Launcher defaults</summary>

Choose your game folder and confirm the resolution. In borderless mode, match the Windows desktop resolution to avoid extra scaling.

| Setting | Fresh install |
|---|---|
| Console | Xbox Series X |
| Resolution | Your display’s native resolution |
| Display mode | Borderless |
| Frame rate cap, V-Sync and HDR | Off |
| Ultrawide view (Hor+) | On automatically for resolutions wider than 16:9 |
| Upscaler | AMD FSR Native (1:1) |
| Frame generation | Off |
| Keep the HUD sharp | Off |
| Texture detail | Default (set in game) |
| Exposure | Set in game |
| Ray tracing | On |
| Light RT & Volumetrics | On |
| Neural rendering | Off |
| Shader compiling | Compile all |
| Compile threads | High |
| Anti-hitch shader wait | Off |
| Stream budget | Default |
| High FPS tweaks | Off |
| Draw distance, small-object culling, grass, trees, vehicle bias, vehicle HD and particles | Set in game |

Under **Performance**, set **Native FP16 math** to **Auto** and enable **Fast byte and register selection**. These are fresh-install defaults. Recommended restores these values.

For more FPS, try **High FPS**. For 2/3 scale with frame generation off, choose **Game Default**.

</details>

## Troubleshooting

Leave room for the Windows pagefile and shader cache.

- The installer includes the runtime, Direct3D components, AMD FidelityFX libraries and launcher integration files. YouTube streaming needs internet access and the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). If playback fails, the game launcher remains usable. **+ Music** accepts local tracks.
- Check **logs/play.log** after a failure. Include your GPU, driver, resolution and chosen preset when reporting issues. Remove personal paths before posting logs. For shader problems, compare with Native FP16 and Fast permutation disabled.
- Use **Check for updates** to check GitHub. Click the offered version to download the installer. Close any running game first.
- **Builds** includes Sousa’s AMD repository on GTAHub. Select **Check all for updates** to refresh the catalog, then choose a project and **All versions** to browse earlier releases. **Latest** returns to the current stable release. Only compatible standalone Windows ZIPs can be imported. Review the publisher, version and file before downloading. Imports stay separate and run only when you choose **Run build**.
- Imported builds run separately. Use trusted sources and back up any saves in an imported folder before removing it.

## Reflection and lighting settings

Setup and Settings keep the setting name, controls and help text. Recommendation badges and default subtitles have been removed. Ray tracing and volumetric controls still show captured game defaults inside their selectors after the first run for each console profile.

On the observed Series X profile, reflection quality shows **Default (Low)** when the game controls it. Selecting **Low** explicitly stores that override. Game Default and Kestrel Preset clear shadow and volumetric overrides and disable frame generation. Game Default uses the game’s internal 2/3 scale. Kestrel Preset uses FSR Balanced at 0.58 with sharpening set to 1. The launcher rereads graphics settings after play.

## Presets and display

Quick presets and Setup list Recommended, Kestrel Preset, High FPS, Game Default, Tinker in-game and No FG / No upscaling in that order. Kestrel Preset disables Keep the HUD sharp while frame generation is off. Hor+ and loading artwork follow the output resolution automatically. Hor+ turns off at 16:9 or narrower.

## Native rendering and frame generation

**Upscaler Off · 1:1** locks Upscaler quality to Native (100%). The launcher overrides saved quality values and requests 1/1 from the game. Kestrel also overrides the game's render-size callback when available. The game's temporal anti-aliasing stays disabled across all presets. **Game preset · 67%** intentionally uses 2/3 scale.

**Frame generation Off** replaces the old No Frame Gen switch. It skips generator setup, HUD capture and generated-frame presentation, including when using FSR for upscaling. The generator and HUD options are disabled. To change frame generation while playing, choose Set in game before launch. Selecting a multiplier with the upscaler off enables FSR.

## Hor+ ultrawide lighting fix

Hor+ widens the horizontal field of view while keeping the vertical framing. Choose a resolution wider than 16:9 to enable it automatically. **Leave Hor+ on for ultrawide play.** This fix applies automatically and also helps high-resolution 16:9 modes such as native 4K.

### Why blocks could stay on screen

When moving from outdoors into a room, you might see bright rectangular patches that stay in the same place on screen as you turn the camera. One possible cause was incomplete indirect lighting. The game divides the image into 16 × 16 pixel tiles and can request eight groups of GPU work per tile. At native 3440 × 1440 that comes to 215 × 90 × 8, or **154,800 groups**.

Direct3D 12 allows 65,535 groups along the X axis of a single dispatch. Kestrel previously reserved two dispatches. When a request exceeded their combined capacity of 131,070, the old code fell back to just **65,535** groups. Tiles left untouched could retain lighting from an earlier frame.

### What changed in 2.1

Kestrel now sizes the work for the output resolution and splits large requests into consecutive batches. At 3440 × 1440 the three batches cover 65,535 + 65,535 + 23,730 groups. Each batch resumes where the previous one ended. The camera, render scale and shader preload settings stay the same.

| Native resolution | Full lighting pass | Dispatches needed |
| --- | ---: | ---: |
| 2560 × 1440 | 115,200 groups | 2 |
| 3440 × 1440 | 154,800 groups | 3 |
| 3840 × 2160 | 259,200 groups | 4 |
| 5120 × 1440 | 230,400 groups | 4 |
| 5120 × 2160 | 345,600 groups | 6 |

The Windows software renderer (WARP) reproduced the old cutoff and verified complete dispatch records for the sizes above. The six-dispatch limit can still be exceeded at larger resolutions such as 8K. Processing more lighting can cost GPU time. Visual results on Radeon still need confirmation. If blocks persist, please include a screenshot with F3 open, your GPU and driver, and the location where it happens.

## Ray tracing and CPU performance

The installer can upgrade the previous public installation in place. Close the launcher and game and back up your saves before updating.

Settings → Performance has four independent switches. All start enabled. Restart the game after changing them.

- The table covers 64 ray tracing programs with 397 sites. Kestrel uses 58 programs with 367 sites. Six translated programs triggered access violations during local Direct3D 12 pipeline creation, so Kestrel uses the bundled replacements for those six. Disable this switch for the legacy replacement path.
- Texture lookup cache reuses recent texture lookups on each CPU thread.
- Buffer lookup cache reuses weak buffer references within a command list.
- Descriptor lock striping distributes descriptor work across more locks.

Compile All still runs before gameplay when selected. Alias sharing stays disabled. Allow the shader cache to settle after a change. Compare a repeat run on the same route with all four off, the three CPU options alone, RT tables alone and finally all four on. Watch for visual changes in shadows, reflections and lighting. Gameplay performance is unverified.

## Changes in 2.0.0.11

**Game Default** restores the game's graphics settings with 2/3 scaling. **Kestrel Preset** uses FSR Balanced at 0.58 with sharpening set to 1. Both disable frame generation, reset saved quality overrides including directional shadows and preserve the selected display resolution, FPS cap, controls and shader preparation settings.

## Changes in 2.0.0.10

Kestrel prepares the DirectX 12 device before starting the game. The loading screen shows this step, and the log records how long it takes.

## Changes in 2.0.0.9

Alt+Tab keeps the loading slideshow active. Return to the game to resume automatic Player confirmation. Both progress displays now share the same pipeline and shader record counts. Workers share a queue during shader preparation.

## Changes in 2.0.0.8

- **Settings** now groups Graphics, Performance and Controls under one top-level tab.
- The loading slideshow keeps the launcher's music controls available until the gameplay handoff. Startup skips the intro and can confirm the recognized Player prompt. Use **Show game** if manual input is needed.
- The 14-track queue opens with **RHYNO** by Travis Scott, followed by **Love Is a Long Road**. New installs start at 40/100. Zero mutes playback. Volume is reapplied on track changes. YouTube chooses quality automatically and requires internet access and WebView2.
- **Upscaler Off** requests 1:1 rendering, bypasses the external upscaler and disables frame generation. Native rendering can increase GPU load and VRAM use.
- **RT Parallel BLAS** enables **RT Narrow Barriers**. Turning the barriers off disables parallel BLAS. The launcher resolves conflicts between full shader preloading and chunk loading, links Atlas texture ranking to the Mid-Layer budget and disables alias sharing.

- Native FP16 capability detection and shader optimization work adapted from **SASKOMANDO / SAS Launcher**. **ciips** is credited for **Atlas**. See [CREDITS.md](CREDITS.md) and [NOTICE](NOTICE) for upstream details.
- Verified launcher playback, preset values and render-size calculations. Full gameplay stability and performance across Radeon models remain unverified. No FPS gain is guaranteed.

## Source

Run `cargo build --release -p larp` with the repository toolchain. Build the Windows launcher with `powershell -NoProfile -ExecutionPolicy Bypass -File launcher/build.ps1 -Version 3.5.0.0`. The build restores a SHA-256 pinned WebView2 SDK from NuGet. Keep the player directory, WebView2 DLLs and notices beside the launcher. The runtime belongs in `bin/kestrel.exe`. The installer supplies the additional runtime libraries. See [3.1 notes](docs/3.1.md) for rendering and startup details.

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
- **Streamlined Live Overlay & Preset Defaults:** Concise F1/F2 live status bar, Ultrawide Hor+ and uncapped FPS defaults on Recommended/High FPS presets, built-in savefile transfer with automatic backup, and **Check for Updates**.

### `v1.3.8` — Cross-CPU Portability & RDNA 2 / 3 / 4 Crash Resolution
- **Portable `x86-64` Release Compilation (`.cargo/config.toml`):** Removed `-C target-cpu=native` so compiled binaries run across all user CPUs without AVX-512/host-ISA `0xC0000005` crashes.
- **Safe `perf_flags` Defaults (`crates/larp-gpu/src/perf_flags.rs`):** Keeps all 7 proven `v1.3.5` optimizations enabled by default while gating newer speculative fast-paths (`LARP_OPT_DRAW_FAST`, `LARP_OPT_BARRIER_DEDUP`, `LARP_OPT_EARLY_COPY`, `LARP_OPT_PRE_COPY`) behind opt-in env flags (`=1`), resolving `0x887A0005` descriptor heap page faults and `0xC0000005` access violations on RDNA 2 (RX 6000), RDNA 3 (RX 7000), and RDNA 4 (RX 9000) hardware.
- **Clean Release Packaging (`launcher/build-installer.ps1`):** Pulls directly from `target\release\larp.exe`, strips devbuild labels (`v1.3.8 · Release build`), and excludes local `cache\`, `logs\`, and `data\` folders from `Kestrel-Setup.exe`.

## Graphics components

- [Intel XeSS SDK](https://github.com/intel/xess/tree/de0fb9c1c510661c571164e1418ceca8101dab69) with the Intel Simplified Software License included beside each runtime.
- [OptiScaler](https://github.com/optiscaler/OptiScaler) via [RedDukeDev 1.4.1](https://github.com/RedDukeDev/dlss5-nr-amd-custom/releases/tag/1.4.1). [Matching OptiScaler source and build instructions](https://github.com/RedDukeDev/OptiScaler/tree/4cc159a2473ed9a23c7a3d8e73f61619da5d5c88). The isolated winmm.dll is the unmodified OptiScaler binary from that package. Its GPL license is included. Kestrel configures XeSS input and output in OptiScaler.ini.
- Weather recovery by [sov87](https://github.com/sov87/larp-weather-fix). Thanks to the AMD FidelityFX contributors.
