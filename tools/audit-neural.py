"""Read-only inventory of RedDukeDev 1.4.1. Never extracts or runs archive code."""
from pathlib import Path
import hashlib
import sys
import zipfile

PIN = "699310900fc3928aa1195886c474d86e4ddd6d49c5467cfaa60d019c1b63f05b"
PREFIX = "dlss5-nr-amd-custom/OptiScaler/dlss5nr/"
FILES = """LICENSE THIRD_PARTY.md README.md dlss5nr_runtime.dll dlss5nr_host.exe
nvngx_dlssnr.dll kernels/kernels.txt zluda/cubin_fatbin_map.txt
zluda/nvapi64.dll zluda/nvcuda.dll zluda/nvngx.dll zluda/zluda_nvapi.dll zluda/zluda_real.dll""".split()


def digest(stream):
    h = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
        h.update(chunk)
    return h.hexdigest()


def inventory(path):
    with path.open("rb") as stream:
        if digest(stream) != PIN:
            raise SystemExit("Incorrect 1.4.1 archive SHA256")
        with zipfile.ZipFile(stream) as archive:
            kernels = archive.read(PREFIX + "kernels/kernels.txt").decode()
            names = set(FILES)
            for line in kernels.splitlines():
                words = line.split("#")[0].split()
                if words and words[1].endswith(".hsaco"):
                    names.add("kernels/" + words[1])
            for name in sorted(names):
                with archive.open(PREFIX + name) as item:
                    print(digest(item), " bin/dlss5nr/" + name)


if __name__ == "__main__":
    inventory(Path(sys.argv[1]))
