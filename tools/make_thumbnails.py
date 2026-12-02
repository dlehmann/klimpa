#!/usr/bin/env python3
"""Create video thumbnails and course covers for Klimpa.

For every video below VIDEOS_DIR (default: ./videos) a sidecar JPEG with the
same stem is written next to it ("Part 1.mp4" -> "Part 1.jpg", 480x270).
Every course folder (direct subfolder of VIDEOS_DIR) gets a "cover.jpg"
(1280x720) taken from its first video, unless a cover already exists.
Existing images are never overwritten, so re-runs only process new media.

Requires ffmpeg/ffprobe. Optional: Pillow (used to reject dark frames).

Usage: tools/make_thumbnails.py [VIDEOS_DIR] [--force]
"""
import os
import shutil
import re
import subprocess
import sys
import tempfile
from pathlib import Path

IMAGE_EXTS = ("jpg", "jpeg", "png", "webp")
VIDEO_EXTS = {".mp4", ".mkv", ".mov", ".webm", ".avi", ".m4v"}
THUMB_SIZE = (480, 270)
COVER_SIZE = (1280, 720)
# Relative positions tried in order until a frame is bright enough.
POSITIONS = (0.20, 0.35, 0.50, 0.10, 0.65)
MIN_BRIGHTNESS = 25  # mean luma 0..255

try:
    from PIL import Image, ImageStat
except ImportError:  # brightness check is optional
    Image = None


def natural_key(path):
    return [int(t) if t.isdigit() else t.lower() for t in re.split(r"(\d+)", str(path))]


def duration_of(video):
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration",
         "-of", "default=nw=1:nk=1", str(video)],
        capture_output=True, text=True,
    ).stdout.strip()
    try:
        return float(out)
    except ValueError:
        return 0.0


def brightness(jpg):
    if Image is None:
        return 255
    with Image.open(jpg) as im:
        return ImageStat.Stat(im.convert("L")).mean[0]


def grab_frame(video, target, size):
    """Write a representative frame of `video` to `target`, cropped to `size`."""
    w, h = size
    dur = duration_of(video)
    vf = (f"thumbnail=75,scale={w}:{h}:force_original_aspect_ratio=increase,"
          f"crop={w}:{h},setsar=1")
    best = None  # (brightness, tmpfile)
    tmpdir = tempfile.mkdtemp(prefix="thumb-")
    try:
        for i, pos in enumerate(POSITIONS):
            tmp = os.path.join(tmpdir, f"{i}.jpg")
            start = max(0.0, dur * pos) if dur > 0 else 0.0
            cmd = ["ffmpeg", "-nostdin", "-v", "error", "-y", "-ss", f"{start:.2f}",
                   "-i", str(video), "-vf", vf, "-frames:v", "1", "-q:v", "3", tmp]
            if subprocess.run(cmd).returncode != 0 or not os.path.exists(tmp):
                continue
            b = brightness(tmp)
            if best is None or b > best[0]:
                best = (b, tmp)
            if b >= MIN_BRIGHTNESS:
                break
        if best is None:
            return False
        shutil.move(best[1], target)
        return True
    finally:
        for f in os.listdir(tmpdir):
            os.remove(os.path.join(tmpdir, f))
        os.rmdir(tmpdir)


def has_image(directory, stem):
    """True if a picture `<stem>.<jpg|jpeg|png|webp>` (any case) exists, like the app checks."""
    return any((directory / f"{stem}.{e}").is_file()
               for ext in IMAGE_EXTS for e in (ext, ext.upper()))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    force = "--force" in sys.argv
    root = Path(args[0] if args else "videos")
    if not root.is_dir():
        sys.exit(f"{root}: not a directory")

    videos = sorted((p for p in root.rglob("*")
                     if p.is_file() and p.suffix.lower() in VIDEO_EXTS), key=natural_key)
    made = skipped = failed = 0
    for v in videos:
        target = v.with_suffix(".jpg")
        if has_image(v.parent, v.stem) and not force:
            skipped += 1
            continue
        if grab_frame(v, target, THUMB_SIZE):
            made += 1
            print(f"thumb  {target}")
        else:
            failed += 1
            print(f"FAILED {v}", file=sys.stderr)

    covers = 0
    for course in sorted(p for p in root.iterdir() if p.is_dir()):
        cover = course / "cover.jpg"
        if has_image(course, "cover") and not force:
            continue
        course_videos = [v for v in videos if course in v.parents]
        if not course_videos:
            continue
        # The very first video is often a title/intro; it is still the most
        # representative, and grab_frame skips dark frames.
        if grab_frame(course_videos[0], cover, COVER_SIZE):
            covers += 1
            print(f"cover  {cover}")

    print(f"videos: {len(videos)}, thumbnails created: {made}, "
          f"already present: {skipped}, failed: {failed}, covers created: {covers}")


if __name__ == "__main__":
    main()
