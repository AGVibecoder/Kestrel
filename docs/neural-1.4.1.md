# Radeon neural runtime review

This inventory is **blocked for distribution**. It is a candidate list for testing, with no installer approval.

Run `python tools/audit-neural.py dlss5-nr-amd-custom.zip` against the [1.4.1 release](https://github.com/RedDukeDev/dlss5-nr-amd-custom/releases/tag/1.4.1). Compare stdout with neural-1.4.1.sha256. Each bin/dlss5nr path maps to the same relative path under dlss5-nr-amd-custom/OptiScaler/dlss5nr in that archive.

* Keep LICENSE, THIRD_PARTY.md and README.md. RedDukeDev identifies the runtime and native neural kernels as MIT. Retain the copyright and permission notice. Confirm whether the host helper is necessary in process.
* [Upstream notices](https://github.com/RedDukeDev/dlss5-nr-amd-custom/blob/1.4.1/THIRD_PARTY.md) identify ZLUDA as MIT / Apache-2.0. Collect the matching submodule notices and verify each proxy and map before staging.
* The NVIDIA model nvngx_dlssnr.dll 310.9.16.0 needs separate redistribution evidence. Inclusion in another archive is insufficient.
* Verify AMD driver and HIP runtime prerequisites on a clean supported PC. No HIP SDK or system DLLs are approved for bundling here.
* Exclude computed caches, logs, OptiScaler, DXVK, SR, RR and FG packages. Verify startup without the upstream precomputed database before approving this subset.

Kestrel discovers dlss5nr_runtime.dll from bin/dlss5nr. Confirm create, default_settings, set_settings, process, present and get_status exports with the dlss5nr_ prefix. Sync additionally needs process_queue. Keep neural off by default. Hash validation does not test the ABI, motion or output.
