"""Fetch the pinned Mesa software OpenGL fallback (llvmpipe).

Most desktops have a vendor OpenGL driver, but clean Hyper-V / RDP / basic
display sessions only expose Microsoft's OpenGL 1.1. egui_glow needs OpenGL
2.0+, so the app keeps Mesa's software renderer as a fallback and activates it
only when the system OpenGL probe fails. The fallback is never loaded on
machines with a working OpenGL 2.0+ driver.

Usage:
    python vendor/fetch_mesa.py            # skip if already present
    python vendor/fetch_mesa.py --force    # re-download
    python vendor/fetch_mesa.py --list     # show what is pinned
"""

import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import urllib.request

BUILD = "pal1000/mesa-dist-win 26.3.3 (msvc release)"
ARCHIVE_URL = "https://github.com/pal1000/mesa-dist-win/releases/download/26.3.3/mesa3d-26.3.3-release-msvc.7z"
ARCHIVE_SHA256 = "13e1eac06eae95235d9fc539479e76249aae620073db2a9f3724c25a4d92f48c"
ARCHIVE_SIZE = 66311245
FILES = {
    "opengl32.dll": "096d79fd497f064d8b8876a2d836365f42f31755e08b0e80e2a86d71748fcd5f",
    "libgallium_wgl.dll": "05e99522986d33fa8189978e508adb65c6cf4b37178373f6bc74950e81ebb560",
}

HERE = os.path.dirname(os.path.abspath(__file__))
DEST = os.path.join(HERE, "mesa")
CACHE = os.path.join(DEST, "mesa3d-release.7z")


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def download(url, path):
    proxy = os.environ.get("HTTPS_PROXY") or os.environ.get("https_proxy")
    handlers = [urllib.request.ProxyHandler({"http": proxy, "https": proxy})] if proxy else []
    opener = urllib.request.build_opener(*handlers)
    opener.addheaders = [("User-Agent", "Mozilla/5.0")]
    with opener.open(url, timeout=300) as src, open(path, "wb") as dst:
        total = int(src.headers.get("Content-Length") or 0)
        done = 0
        while True:
            chunk = src.read(1 << 20)
            if not chunk:
                break
            dst.write(chunk)
            done += len(chunk)
            if total:
                sys.stdout.write("\r  %5.1f%% of %.1f MB" % (100.0 * done / total, total / 1048576.0))
                sys.stdout.flush()
    sys.stdout.write("\n")


def extract(archive, target_dir):
    seven = shutil.which("7z") or r"C:\Program Files\7-Zip\7z.exe"
    if not os.path.isfile(seven):
        return False
    members = ["x64\\" + name for name in FILES]
    result = subprocess.run([seven, "e", archive, *members, "-o" + target_dir, "-y"], capture_output=True, text=True)
    return result.returncode == 0 and all(os.path.isfile(os.path.join(target_dir, name)) for name in FILES)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--force", action="store_true", help="re-download even if the Mesa files are present")
    parser.add_argument("--list", action="store_true", help="show what is pinned and exit")
    args = parser.parse_args()

    if args.list:
        print("build   : %s" % BUILD)
        print("archive : %s" % ARCHIVE_URL)
        print("  sha256: %s (%d bytes)" % (ARCHIVE_SHA256, ARCHIVE_SIZE))
        for name, digest in FILES.items():
            print("runtime : %s sha256 %s" % (name, digest))
        return 0

    targets = {name: os.path.join(DEST, name) for name in FILES}
    if all(os.path.isfile(path) for path in targets.values()) and not args.force:
        bad = [name for name, path in targets.items() if sha256(path) != FILES[name]]
        if not bad:
            print("Mesa software OpenGL fallback already present and verified")
            return 0
        print("Mesa files present but hash mismatch: %s" % ", ".join(bad))
        return 1

    os.makedirs(DEST, exist_ok=True)
    if not os.path.isfile(CACHE) or args.force:
        print("downloading %s" % ARCHIVE_URL)
        download(ARCHIVE_URL, CACHE)
    else:
        print("using cached %s" % CACHE)
    got = sha256(CACHE)
    if got != ARCHIVE_SHA256:
        print("archive hash mismatch, refusing to use it\n  expected %s\n  actual   %s" % (ARCHIVE_SHA256, got))
        if os.path.isfile(CACHE):
            os.remove(CACHE)
        return 1
    if os.path.getsize(CACHE) != ARCHIVE_SIZE:
        print("archive size mismatch: expected %d, got %d" % (ARCHIVE_SIZE, os.path.getsize(CACHE)))
        return 1
    print("archive sha256 verified")
    with tempfile.TemporaryDirectory(prefix="anque-mesa-") as stage:
        if not extract(CACHE, stage):
            print("could not extract the Mesa runtime from the archive")
            return 1
        for name, digest in FILES.items():
            staged = os.path.join(stage, name)
            got = sha256(staged)
            if got != digest:
                print("extracted %s hash mismatch\n  expected %s\n  actual   %s" % (name, digest, got))
                return 1
            shutil.copyfile(staged, targets[name])
    if os.path.isfile(CACHE):
        os.remove(CACHE)
    print("Mesa software OpenGL fallback verified and installed at %s" % DEST)
    print("note: Mesa is distributed under its MIT-style license; see https://docs.mesa3d.org/license.html")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
