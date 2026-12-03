#!/usr/bin/env python3
"""Write a course.json for each course folder, listing the lessons in their current order.

Usage: make_course_json.py VIDEOS_DIR [--force]

The order is the same natural sort the app uses without a course.json ("Part 2" before
"Part 10"), so the generated file is a starting point: reorder the entries or add
"title" overrides afterwards. Existing course.json files are kept unless --force is given.
"""
import json
import re
import sys
from pathlib import Path

IMAGE_EXT = {"jpg", "jpeg", "png", "webp"}
VIDEO_EXT = {"mp4", "mkv", "mov", "webm", "avi", "m4v"}
AUDIO_EXT = {"mp3", "ogg", "flac", "wav", "m4a", "opus"}


def natural_key(name):
    return [(0, int(t), "") if t.isdigit() else (1, 0, t.lower()) for t in re.split(r"(\d+)", name) if t]


def ext(path):
    return path.suffix[1:].lower()


def collect(course_dir, directory, out):
    entries = sorted(directory.iterdir(), key=lambda p: natural_key(p.name))
    media_stems = {p.stem for p in entries if p.is_file() and ext(p) in VIDEO_EXT | AUDIO_EXT}
    for path in entries:
        if path.is_dir():
            collect(course_dir, path, out)
            continue
        e = ext(path)
        if e in VIDEO_EXT or e in AUDIO_EXT:
            out.append(path)
        elif e in IMAGE_EXT and path.stem not in media_stems and not (
            directory == course_dir and path.stem == "cover"
        ):
            out.append(path)


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    force = "--force" in sys.argv
    if len(args) != 1:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    videos = Path(args[0])
    for course_dir in sorted((p for p in videos.iterdir() if p.is_dir()), key=lambda p: natural_key(p.name)):
        target = course_dir / "course.json"
        if target.exists() and not force:
            print(f"keeping   {target}")
            continue
        lessons = []
        collect(course_dir, course_dir, lessons)
        data = {
            "title": course_dir.name,
            "description": "",
            "type": "course",
            "lessons": [p.relative_to(course_dir).as_posix() for p in lessons],
        }
        target.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(f"wrote     {target} ({len(lessons)} lessons)")


if __name__ == "__main__":
    main()
