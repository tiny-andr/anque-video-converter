"""Fetch the pinned libmpv runtime used by the in-app trim preview.

The 123 MB libmpv-2.dll is fetched rather than committed. Only the preview
engine needs it: the application does not load the DLL at startup and never
touches it outside the trim window. The archive and extracted binary are both
SHA-256 pinned so a silently replaced upstream build fails loudly.

Usage:
    python vendor/fetch_libmpv.py            # skip if already present
    python vendor/fetch_libmpv.py --force    # re-download
    python vendor/fetch_libmpv.py --list     # show what is pinned
"""

import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import urllib.request

BUILD = "shinchiro/mpv-winbuild-cmake 20261210 (git-afd386480c)"
ARCHIVE_URL = "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/mpv-dev-x86_64-20261210-git-afd386480c.7z"
ARCHIVE_SHA256 = "9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5"
ARCHIVE_SIZE = 32156873
DLL_MEMBER = "libmpv-2.dll"
DLL_SHA256 = "0cdea144d82472c0fa7b74e6184d30cbea123d2bcad9f4f8dec9bded4fccb62a"
DLL_SIZE = 123267584

HERE = os.path.dirname(os.path.abspath(__file__))
DEST = os.path.join(HERE, "libmpv")
TARGET = os.path.join(DEST, DLL_MEMBER)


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
    """Extract one archive-root member. Uses 7-Zip if present, then bsdtar."""
    seven = shutil.which("7z") or r"C:\Program Files\7-Zip\7z.exe"
    if os.path.isfile(seven):
        result = subprocess.run([seven, "e", archive, DLL_MEMBER, "-o" + target_dir, "-y"], capture_output=True, text=True)
        if result.returncode == 0 and os.path.isfile(os.path.join(target_dir, DLL_MEMBER)):
            return True
    tar = shutil.which("tar") or r"C:\Windows\System32\tar.exe"
    if os.path.isfile(tar):
        result = subprocess.run([tar, "-xf", archive, "-C", target_dir, DLL_MEMBER], capture_output=True, text=True)
        if result.returncode == 0 and os.path.isfile(os.path.join(target_dir, DLL_MEMBER)):
            return True
    # Pure-Python fallback needs the py7zr package; the two native tools above
    # are present on stock Windows 11 / this project's build machine.
    try:
        import py7zr  # type: ignore
        with py7zr.SevenZipFile(archive, "r") as z:
            z.extract(path=target_dir, targets=[DLL_MEMBER])
        return os.path.isfile(os.path.join(target_dir, DLL_MEMBER))
    except Exception:
        return False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--force", action="store_true", help="re-download even if libmpv-2.dll is present")
    parser.add_argument("--list", action="store_true", help="print the pinned build and exit")
    args = parser.parse_args()

    if args.list:
        print("build   : %s" % BUILD)
        print("archive : %s" % ARCHIVE_URL)
        print("  sha256: %s (%d bytes)" % (ARCHIVE_SHA256, ARCHIVE_SIZE))
        print("runtime : %s sha256 %s (%d bytes)" % (DLL_MEMBER, DLL_SHA256, DLL_SIZE))
        return 0

    if os.path.isfile(TARGET) and not args.force:
        got = sha256(TARGET)
        if got == DLL_SHA256:
            print("libmpv-2.dll already present and verified (%s...)" % got[:16])
            return 0
        print("libmpv-2.dll present but its hash does not match the pin")
        print("  expected %s\n  actual   %s" % (DLL_SHA256, got))
        return 1

    os.makedirs(DEST, exist_ok=True)
    cache = os.path.join(DEST, "mpv-dev.7z")
    if not os.path.isfile(cache) or args.force:
        print("downloading %s" % ARCHIVE_URL)
        download(ARCHIVE_URL, cache)
    else:
        print("using cached %s" % cache)
    got = sha256(cache)
    if got != ARCHIVE_SHA256:
        print("archive hash mismatch, refusing to use it\n  expected %s\n  actual   %s" % (ARCHIVE_SHA256, got))
        if os.path.isfile(cache):
            os.remove(cache)
        return 1
    print("archive sha256 verified")
    with tempfile.TemporaryDirectory(prefix="anque-libmpv-") as stage:
        if not extract(cache, stage):
            print("could not extract %s from the archive" % DLL_MEMBER)
            return 1
        staged = os.path.join(stage, DLL_MEMBER)
        got = sha256(staged)
        if got != DLL_SHA256:
            print("extracted DLL hash mismatch\n  expected %s\n  actual   %s" % (DLL_SHA256, got))
            return 1
        try:
            os.replace(staged, TARGET)
        except OSError:
            # The stage directory may be on another drive (C: vs H:).
            shutil.copyfile(staged, TARGET)
    if os.path.isfile(cache):
        os.remove(cache)
    print("libmpv-2.dll verified and installed at %s" % TARGET)
    print("note: upstream archive contains the runtime and headers only; include")
    print("      mpv's license notices from https://github.com/mpv-player/mpv when redistributing.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())