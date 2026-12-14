# Kestrel Graphics Local

This Windows x64 evaluation build installs separately from Kestrel 3.0. It includes the pipeline preload changes and keeps the existing presets. Select Settings > Graphics and restart the game after changing the upscaler.

- **Intel XeSS** uses the Intel Direct3D 12 super-resolution runtime. Native selects XeSS anti-aliasing. Quality uses approximately 67% of each output dimension. Selecting Set in game for quality uses Quality with these two backends.
- **OptiScaler** starts an isolated copy of the same Kestrel executable. XeSS supplies the inputs. The initial output is XeSS. The in-game label identifies the input because the output can change within OptiScaler. Other builds and the main Kestrel executable do not load this proxy.
- **Neural rendering** uses the AMD dlss5nr runtime. Select AMD and enable an upscaler first. Start with neural rendering off to measure performance. This package does not install GPU drivers.
- **Off** keeps the standard Kestrel native path. XeSS and OptiScaler do not supply frame generation in this integration. The launcher's separate frame generation setting still applies.

The title passes resources through Kestrel's FidelityFX bridge. A failed XeSS initialization or dispatch falls back to AMD FSR. The optional libraries can allocate their own memory and create internal pipelines. The previous preload measurements do not cover those libraries.

## Verification

Run the launcher build followed by tools/test-super-resolution.ps1. Run cargo test --offline -p larp-gpu --lib and cargo build --offline --release -p larp. The package script takes a clean Kestrel stage, the pinned Intel SDK directory, RedDukeDev 1.4.1 ZIP, Inno Setup compiler and output directory, in that order. Never use an installed game or user profile as the clean stage.

Before publication, validate the title's motion vectors, exposure, jitter, output resolution, cutscene transitions, cache activity, VRAM and frame times on Radeon. Verify the neural result count advances. Confirm clean-machine dependencies and distribution permissions, including the NVIDIA model, plus notices and corresponding source for the OptiScaler fork. This local build is excluded from publication.
