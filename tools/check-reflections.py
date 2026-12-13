"""Run each excluded translation in a separate process. Never touches the game cache."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

SHADERS = ("0fa0a1fcb90a8d21", "381ef16494cc782d", "41d9434155880e8a",
           "6d7fe7745ab9c6d8", "08e50a381bf0a55d", "8e5d070d8d4793ea")
ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--no-fp16", action="store_true")
    parser.add_argument("--no-opt", action="store_true")
    parser.add_argument("--shader", choices=SHADERS)
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("LARP_", "KESTREL_"))}
    env["KESTREL_TEST_RPF"] = str(archive)
    env["KESTREL_TEST_FP16"] = "0" if args.no_fp16 else "1"
    if args.no_opt:
        env["LARP_SHADER_OPT"] = "0"
    build = subprocess.run(["cargo", "test", "--offline", "--locked", "-p", "larp-shader",
                            "--features", "host", "--lib", "--no-run", "--message-format=json"],
                           cwd=ROOT, env=env, stdout=subprocess.PIPE, check=True)
    exe, = [r["executable"] for r in map(json.loads, build.stdout.splitlines())
            if r.get("executable") and r["target"]["name"] == "larp_shader"]
    failed = False
    for shader in ([args.shader] if args.shader else SHADERS):
        env["KESTREL_TEST_SHADER"] = shader
        try:
            run = subprocess.run([exe, "--ignored", "--exact", "emit::sites::isolated_reflection",
                                  "--nocapture"], cwd=ROOT, env=env, stdout=subprocess.PIPE,
                                 stderr=subprocess.STDOUT, timeout=120)
        except subprocess.TimeoutExpired:
            print(shader, "timeout", flush=True)
            failed = True
            continue
        log = run.stdout.decode(errors="replace")
        stages = [line for line in log.splitlines() if line.startswith(shader + " ")]
        ok = run.returncode == 0 and stages and stages[-1] == shader + " passed"
        if not ok:
            failed = True
            print(log[-1500:], file=sys.stderr)
        print(shader, stages[-1].split()[-1] if stages else "no stage",
              f"0x{run.returncode & 0xffffffff:08x}", flush=True)
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
