#!/usr/bin/env python3
"""Read bundled FFmpeg encoder enums and compare them with src/formats.rs.

Read-only: runs `-h encoder=...` only and never initializes an encoder.
"""
from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
FFMPEG = ROOT / "vendor" / "ffmpeg" / "ffmpeg.exe"
FORMATS = ROOT / "src" / "formats.rs"
WANTED = {
    "preset", "quality", "tune", "rc", "cq", "crf", "qp", "qp_i", "qp_p", "qp_b",
    "global_quality", "look_ahead", "look_ahead_depth", "rc-lookahead", "rc_lookahead",
    "extbrc", "mbbrc", "rdo", "low_power",
}


def project_encoders() -> list[str]:
    names = re.findall(r'\bcodec:\s*"([^"]+)"', FORMATS.read_text(encoding="utf-8"))
    return list(dict.fromkeys(names))


def facts(ffmpeg: Path, encoder: str) -> list[str]:
    proc = subprocess.run(
        [str(ffmpeg), "-hide_banner", "-loglevel", "debug", "-h", f"encoder={encoder}"],
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=20,
    )
    lines = (proc.stdout + "\n" + proc.stderr).splitlines()
    selected: list[str] = []
    show = False
    for line in lines:
        if re.match(r"^  -\S", line):
            option = re.match(r"^  -([\w.-]+)", line)
            show = bool(option and option.group(1) in WANTED)
        if show and line.strip():
            selected.append(line.rstrip())
    return selected


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("encoders", nargs="*", help="default: every codec named in Backend tables in src/formats.rs")
    parser.add_argument("--ffmpeg", type=Path, default=FFMPEG)
    args = parser.parse_args()
    reconfigure = getattr(sys.stdout, "reconfigure", None)
    if callable(reconfigure):
        reconfigure(encoding="utf-8", errors="replace")
    if not args.ffmpeg.is_file():
        parser.error(f"FFmpeg not found: {args.ffmpeg}")
    encoders = args.encoders or project_encoders()
    if not encoders:
        parser.error("no encoders given or found in src/formats.rs")
    failures = 0
    for enc in encoders:
        rows = facts(args.ffmpeg, enc)
        print(f"\n=== {enc} ===")
        if rows:
            print("\n".join(rows))
        else:
            print("  (no matching options or encoder not found; inspect: ffmpeg -loglevel debug -h encoder=" + enc + ")")
            failures += 1
    return 0 if not failures else 1


if __name__ == "__main__":
    raise SystemExit(main())