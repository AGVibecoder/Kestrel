# Kestrel 3.0 pipeline validation

The preload reconstructs 110 extra graphics states from known game recipes and queues both normal and quad-mask versions. It checks the source and result keys before handing work to the driver. This covers one recorded workload. Other scenes, versions or settings may request additional states. Unexpected requests still render through the normal fallback.

## Local verification

The expanded capture has 83,519 startup recipes and 110 later states. The replay uses the startup records alone to reconstruct the expected keys through both paths. One base can yield multiple cull and stencil combinations. One pair uses separate vertex and pixel shaders from the game archive. A driver cache entry alone cannot identify the shaders and render state needed to create a live pipeline. No game shader payload or personal cache is bundled.

For the replay test, point KESTREL_PSO_CAPTURE at the original local VICPSOS1 file, then run

    cargo test -p larp-gpu --lib replay_startup_only -- --ignored

## Diagnosing a late cached pipeline

A driver blob name hashes translated code and host state. Several different title recipes can use the same blob. To verify a previous miss, set KESTREL_TRACE_PRELOAD to a comma-separated list of 32-character driver blob names from the runtime events. Each successful cached call should have a corresponding watched preload with cached=true and ok=true before the audit starts. Check every distinct watched name, then verify the entire log below. Leave the variable unset for normal play.

## Gameplay acceptance

On a test installation with gameplay logging, repeat the heavy driving and pursuit scene, then quit normally. Test with an empty test cache and again with a warm cache. Avoid clearing the player's working cache. Check each resulting log locally with

    python tools/pipeline_gate.py play.log bin/kestrel.exe

Require 110 resident base and quad pairs, Compile All retention, at least twelve reports of 1,000 or more draws per frame, a matching engine CRC and a clean shutdown. This checks observed activity during that run. It cannot certify every scene. The CRC distinguishes builds and is not a security check.

* The existing queue sample includes unfinished work.
* The runtime pipeline event records each attempted game PSO driver call, frame, cache path, success and elapsed microseconds. A refused cache entry and its retry produce two events. An uncached call can still hit a driver-internal cache.
* A pipeline wait measures time on the requesting thread. It can overlap driver time. Do not add these together.
* Pipeline totals count successful cached loads, successful uncached creations and failures after the render-phase wait. The check rejects any of these, any logged late wait or incomplete evidence. It does not instrument unrelated launcher, driver-internal or third-party graphics work.

The repository publisher requires --pipeline-log before upload. Build a local candidate with --pack-only first and use the exact same engine for validation and publishing. No GitHub Actions are required.
