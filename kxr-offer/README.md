# Kestrel 3.7.5 update offer

The classic Kestrel launcher checks this repository’s Latest release for an asset named Kestrel-Setup.exe. Version 3.7.5 uses this small, interactive program to offer a separate KXR installation.

Build on Windows x64 with .NET Framework 4.8 by running **./build.ps1** from this folder. The output is **dist/Kestrel-Setup.exe**. The launcher icon comes from KXR.

The program ignores old silent-install and folder arguments. It waits for consent, downloads the pinned KXR 1.1 setup from the KXR GitHub release into a temporary directory, verifies its SHA-256 and waits for a second click before opening the normal setup wizard. Keep Kestrel closes the offer. The program leaves the original installation unchanged. It does not import profile data or change the AMD cache.

The offer follows the repository license. When changing releases, update the version, URLs, checksum, file size and displayed text together and check both the accept and decline paths.
