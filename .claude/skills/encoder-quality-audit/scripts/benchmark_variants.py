#!/usr/bin/env python3
"""Encode controlled variants with the bundled FFmpeg and score real outputs.

Artifacts stay under ignored tmp/encoder-quality-audit/<run>/ for visual review.
Metrics compare against the supplied reference, which is itself usually lossy;
VMAF/PSNR/SSIM are evidence, not an absolute ground-truth certificate.
"""
from __future__ import annotations

import argparse
import json
import re
import shlex
import subprocess
import sys
import time
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
FFMPEG = ROOT / "vendor" / "ffmpeg" / "ffmpeg.exe"
AUDIT_ROOT = ROOT / "tmp" / "encoder-quality-audit"
# Approved automatic mapping, used only by the bundled synthetic 4000-nit PQ demo.
# For any other source pass --vf with the actual metadata-derived peak (and --sdr-tags).
HDR10_DEMO_FILTER = ",".join([
    "zscale=tin=smpte2084:min=bt2020nc:pin=bt2020:rin=tv:t=linear:npl=100",
    "format=gbrpf32le",
    "tonemap=tonemap=reinhard:param=0.333333:desat=16:peak=40",
    "zscale=t=bt709:m=bt709:r=tv:p=bt709",
    "format=yuv420p",
    "sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA",
    "sidedata=mode=delete:type=CONTENT_LIGHT_LEVEL",
    "sidedata=mode=delete:type=DYNAMIC_HDR_PLUS",
    "sidedata=mode=delete:type=DOVI_RPU_BUFFER",
    "sidedata=mode=delete:type=DOVI_METADATA",
])
SDR_TAGS = ["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]
FLOAT = r"([0-9]+(?:\.[0-9]+)?)"


def run(cmd: list[str], timeout: int) -> tuple[int, str, float]:
    start = time.monotonic()
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout)
        return proc.returncode, proc.stdout + "\n" + proc.stderr, time.monotonic() - start
    except subprocess.TimeoutExpired:
        return 124, f"timeout after {timeout}s", time.monotonic() - start


def duration_seconds(ffmpeg: str, path: Path) -> float | None:
    _, text, _ = run([ffmpeg, "-hide_banner", "-i", str(path)], 30)
    m = re.search(r"Duration:\s*(\d+):(\d+):(\d+(?:\.\d+)?)", text)
    if not m:
        return None
    h, mnt, sec = m.groups()
    value = int(h) * 3600 + int(mnt) * 60 + float(sec)
    return value if value > 0 else None


def quality_metrics(ffmpeg: str, candidate: Path, reference: Path, timeout: int) -> dict[str, float | None]:
    result: dict[str, float | None] = {"vmaf": None, "psnr_avg": None, "ssim_y": None}
    code, text, _ = run([
        ffmpeg, "-hide_banner", "-nostdin", "-nostats", "-loglevel", "info",
        "-i", str(candidate), "-i", str(reference),
        "-lavfi", "[0:v][1:v]psnr;[0:v][1:v]ssim", "-an", "-f", "null", "-",
    ], timeout)
    if code == 0:
        p = re.search(r"PSNR.*?average:([0-9.]+|inf)", text)
        s = re.search(r"SSIM.*?Y:([0-9.]+)", text)
        result["psnr_avg"] = float(p.group(1)) if p and p.group(1) != "inf" else None
        result["ssim_y"] = float(s.group(1)) if s else None
    code, text, _ = run([
        ffmpeg, "-hide_banner", "-nostdin", "-nostats", "-loglevel", "info",
        "-i", str(candidate), "-i", str(reference),
        "-lavfi", "libvmaf=n_threads=8", "-an", "-f", "null", "-",
    ], timeout)
    if code == 0:
        m = re.search(r"VMAF score:\s*" + FLOAT, text)
        result["vmaf"] = float(m.group(1)) if m else None
    return result


def fmt(value: object, digits: int = 3) -> str:
    return f"{value:.{digits}f}" if isinstance(value, (int, float)) else "n/a"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", type=Path, required=True, help="short read-only input clip")
    parser.add_argument("--reference", type=Path, required=True, help="same frames/resolution as the intended output")
    parser.add_argument("--codec", required=True, help="e.g. h264_qsv, h264_nvenc, h264_amf, libx264")
    parser.add_argument("--variant", action="append", required=True, metavar="NAME=ARGS", help="repeatable; e.g. old=\"-preset 7 -global_quality 28\"")
    parser.add_argument("--filter-preset", choices=["none", "project-hdr10-demo"], default="none")
    parser.add_argument("--vf", help="explicit video filter chain matching the app; cannot combine with a non-none filter preset")
    parser.add_argument("--sdr-tags", action="store_true", help="tag output bt709/tv for an SDR transcode")
    parser.add_argument("--threads", type=int, help="optional encode thread count (mainly CPU encoders)")
    parser.add_argument("--timeout", type=int, default=180, help="seconds per encode/metric process (default 180)")
    parser.add_argument("--run-id", help="directory name under tmp/encoder-quality-audit (default timestamp)")
    args = parser.parse_args()
    reconfigure = getattr(sys.stdout, "reconfigure", None)
    if callable(reconfigure):
        reconfigure(encoding="utf-8", errors="replace")

    source, reference = args.source.resolve(), args.reference.resolve()
    for label, path in (("source", source), ("reference", reference)):
        if not path.is_file():
            parser.error(f"{label} not found: {path}")
    if not FFMPEG.is_file():
        parser.error(f"bundled FFmpeg not found: {FFMPEG}")
    if args.vf and args.filter_preset != "none":
        parser.error("use either --vf or --filter-preset project-hdr10-demo, not both")
    vf = args.vf if args.vf is not None else (HDR10_DEMO_FILTER if args.filter_preset == "project-hdr10-demo" else None)
    sdr_tags = args.sdr_tags or args.filter_preset == "project-hdr10-demo"

    variants: list[tuple[str, list[str]]] = []
    for raw in args.variant:
        name, sep, variant_args = raw.partition("=")
        if not sep or not re.fullmatch(r"[\w-]+", name) or not variant_args.strip():
            parser.error(f"bad --variant {raw!r}; expected NAME=ARGS")
        if any(n == name for n, _ in variants):
            parser.error(f"duplicate variant name: {name}")
        variants.append((name, shlex.split(variant_args, posix=True)))

    if args.run_id and not re.fullmatch(r"[\w.-]+", args.run_id):
        parser.error("--run-id may only contain letters, digits, dot, underscore, hyphen")
    run_id = args.run_id or datetime.now().strftime("%Y%m%d-%H%M%S")
    out_dir = (AUDIT_ROOT / run_id).resolve()
    if AUDIT_ROOT.resolve() not in out_dir.parents:
        parser.error("run directory escapes tmp/encoder-quality-audit")
    out_dir.mkdir(parents=True, exist_ok=False)
    seconds = duration_seconds(str(FFMPEG), reference)
    manifest = {
        "source": str(source), "reference": str(reference), "codec": args.codec,
        "vf": vf, "sdr_tags": sdr_tags, "reference_duration_s": seconds,
        "variants": {name: codec_args for name, codec_args in variants},
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False), encoding="utf-8")

    rows: list[dict[str, str | int | float | None]] = []
    failed = False
    for name, codec_args in variants:
        output = out_dir / f"{name}.mp4"
        cmd = [str(FFMPEG), "-hide_banner", "-nostdin", "-nostats", "-loglevel", "error", "-y", "-i", str(source)]
        cmd += ["-map", "0:v:0", "-an", "-sn", "-dn"]
        if args.threads is not None:
            if args.threads <= 0:
                parser.error("--threads must be positive")
            cmd += ["-threads", str(args.threads)]
        if vf:
            cmd += ["-vf", vf]
        cmd += ["-c:v", args.codec, *codec_args, "-g", "240"]
        if sdr_tags:
            cmd += SDR_TAGS
        cmd += ["-movflags", "+faststart", str(output)]
        code, text, encode_s = run(cmd, args.timeout)
        print(f"{name}: {'encoded' if code == 0 else 'FAILED'} in {encode_s:.1f}s", flush=True)
        row: dict[str, str | int | float | None] = {"variant": name, "status": "ok" if code == 0 else "failed", "encode_s": round(encode_s, 1)}
        if code != 0 or not output.is_file() or output.stat().st_size == 0:
            failed = True
            row["status"] = "failed"
            (out_dir / f"{name}.stderr.txt").write_text(text[-8000:], encoding="utf-8")
            print("  " + " ".join(text.split())[:400], flush=True)
        else:
            size = output.stat().st_size
            row.update({"bytes": size, "MiB": round(size / 1024 / 1024, 3), "kbps": round(size * 8 / seconds / 1000, 1) if seconds else None})
            metrics = quality_metrics(str(FFMPEG), output, reference, args.timeout)
            row.update(metrics)
        rows.append(row)

    columns = ["variant", "status", "MiB", "kbps", "encode_s", "vmaf", "psnr_avg", "ssim_y", "bytes"]
    with (out_dir / "results.tsv").open("w", encoding="utf-8", newline="") as fh:
        fh.write("\t".join(columns) + "\n")
        for row in rows:
            values = []
            for key in columns:
                v = row.get(key)
                values.append("n/a" if v is None else (f"{v:.6f}" if isinstance(v, float) and key in {"vmaf", "psnr_avg", "ssim_y"} else str(v)))
            fh.write("\t".join(values) + "\n")
    print("\n| variant | MiB | kbps | encode s | VMAF | PSNR avg | SSIM-Y |")
    print("|---|---:|---:|---:|---:|---:|---:|")
    for row in rows:
        if row["status"] == "ok":
            print(f"| {row['variant']} | {fmt(row.get('MiB'), 3)} | {fmt(row.get('kbps'), 1)} | {fmt(row.get('encode_s'), 1)} | {fmt(row.get('vmaf'))} | {fmt(row.get('psnr_avg'))} | {fmt(row.get('ssim_y'), 6)} |")
        else:
            print(f"| {row['variant']} | FAILED | | {fmt(row.get('encode_s'), 1)} | | | |")
    print(f"\nArtifacts: {out_dir}\nDuration used for kbps: {seconds if seconds is not None else 'unknown'}; VMAF is relative to the supplied reference.")
    failed = failed or any(row.get("vmaf") is None or row.get("psnr_avg") is None for row in rows)
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())