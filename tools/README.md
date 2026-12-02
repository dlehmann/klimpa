# Media helper scripts

Run from the project root. All scripts skip pictures that already exist (jpg, jpeg, png or webp), so re-running
them after adding media only processes the new files.

| Script | What it does |
|---|---|
| `sf2_presets.py FILE.sf2 …` | Lists bank/program/name of every preset (reads only the `pdta/phdr` chunk). |
| `fetch_instrument_images.py [soundfonts]` | Writes `soundfonts/<stem>/<bank:03>-<program:03>.jpg` for every preset, a cover `soundfonts/<stem>.jpg` and `soundfonts/IMAGE_CREDITS.md`. Photos come from Wikimedia Commons (480x320 JPEG) and are cached in `soundfonts/.image-cache/`. |
| `make_thumbnails.py [videos]` | Writes a 480x270 `<video stem>.jpg` next to every video and a 1280x720 `cover.jpg` in every course folder (needs `ffmpeg`). |

## Instrument images

Each preset is mapped to an instrument key (`preset_key()`: name rules, drum kit rules,
then the General MIDI program table `GM`). Each key in `IMAGES` is either a pinned
Commons file (`File:…`), a category (`Category:…`) or a search query (`?…`).

- Wrong picture? Pin a better file in `IMAGES`, then
  `tools/fetch_instrument_images.py --refetch <key> [<key> …]`.
- `--force` rewrites all preset images from the cache.
- Commons rate-limits fast clients (HTTP 429); the script backs off and retries, and a
  later re-run fills any gaps.

Requires Python 3 with Pillow.
