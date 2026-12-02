#!/usr/bin/env python3
"""Fetch instrument photos from Wikimedia Commons for every SoundFont preset.

For each soundfonts/<name>.sf2 this writes
  soundfonts/<name>/<bank:03>-<program:03>.jpg   (one per preset, 480x320)
  soundfonts/<name>.jpg                          (cover, 480x320)
and soundfonts/IMAGE_CREDITS.md with source, author and license of every photo.

Each preset is mapped to an instrument "key" (see preset_key()); each key is
resolved to one Commons file (pinned title in IMAGES, or the best hit of a
Commons search) and downloaded only once into soundfonts/.image-cache/.
Existing pictures (jpg, jpeg, png or webp) are kept unless --force is given, so your own
pictures are never overwritten and re-runs are fast.

Usage: tools/fetch_instrument_images.py [SOUNDFONT_DIR] [--force] [--refetch KEY ...]
Requires Pillow.
"""
import html
import io
import json
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

from PIL import Image, ImageOps

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sf2_presets import read_presets  # noqa: E402

API = "https://commons.wikimedia.org/w/api.php"
USER_AGENT = "Klimpa-image-fetcher/1.0 (hobby project; python-urllib)"
SIZE = (480, 320)
FREE_LICENSES = re.compile(r"^(cc0|cc[ -]by|public domain|pd|gfdl|attribution|no restrictions|copyrighted free use)", re.I)

# key -> Commons file title ("File:..."), category ("Category:...", first usable
# file is taken) or a search query ("?query").
IMAGES = {
    # Pianos & keyboards
    "steinway": "File:Steinway & Sons concert grand piano, model D-274, manufactured at Steinway's factory in Hamburg, Germany.png",
    "yamaha_grand": "?intitle:Yamaha intitle:grand intitle:piano",
    "concert_grand": "?concert grand piano stage",
    "grand_piano": "?grand piano open lid",
    "upright_piano": "?upright piano",
    "honky_tonk": "?old upright piano saloon",
    "rhodes": "?Fender Rhodes electric piano",
    "dx7": "?Yamaha DX7",
    "harpsichord": "File:Harpsichord MET DT2843a.jpg",
    "clavinet": "File:Hammond Auto-Vari 64 & Hohner Clavinet D6, Vinylizor Studio, London.jpg",
    "celesta": "?celesta instrument",
    "glockenspiel": "?glockenspiel",
    "music_box": "?music box mechanism",
    "vibraphone": "?vibraphone",
    "marimba": "?marimba",
    "xylophone": "?xylophone",
    "tubular_bells": "File:Chimes at XULA.jpg",
    "dulcimer": "?hammered dulcimer",
    "hammond": "?Hammond B3 organ",
    "rotary_organ": "?Leslie speaker",
    "pipe_organ": "?pipe organ church",
    "reed_organ": "?harmonium reed organ",
    "accordion": "?accordion instrument",
    "harmonica": "?harmonica",
    "bandoneon": "?bandoneon",
    # Guitars & basses
    "nylon_guitar": "?classical guitar",
    "steel_guitar": "?acoustic steel-string guitar",
    "twelve_string": "?12-string guitar",
    "jazz_guitar": "?archtop guitar",
    "electric_guitar": "?Fender Stratocaster",
    "les_paul": "?Gibson Les Paul",
    "guitar_amp": "?Marshall amplifier stack",
    "mandolin": "?mandolin",
    "upright_bass": "?double bass jazz",
    "electric_bass": "?Fender Precision Bass",
    "fretless_bass": "?fretless bass guitar",
    "synth_bass": "?Roland TB-303",
    # Strings & orchestra
    "violin": "?intitle:violin bow",
    "viola": "?viola instrument",
    "cello": "?cello",
    "contrabass": "?contrabass orchestra",
    "string_section": "?string section orchestra violins",
    "orchestra": "?symphony orchestra concert hall",
    "harp": "?intitle:pedal intitle:harp",
    "timpani": "?timpani",
    "string_machine": "File:ARPSolina.jpg",
    "choir": "File:Caius Choir in chapel Oct 2024.jpg",
    "singer": "?singer microphone stage",
    # Brass
    "trumpet": "?trumpet",
    "muted_trumpet": "?trumpet mute",
    "trombone": "?trombone",
    "tuba": "File:Banda San Filep - Tuba Player.jpg",
    "french_horn": "File:French horn blue background.jpg",
    "brass_section": "?brass section band trumpets",
    # Reeds & pipes
    "soprano_sax": "?soprano saxophone",
    "alto_sax": "?alto saxophone",
    "tenor_sax": "?tenor saxophone",
    "baritone_sax": "?baritone saxophone",
    "oboe": "?oboe",
    "english_horn": "?cor anglais",
    "bassoon": "?bassoon",
    "clarinet": "?clarinet",
    "piccolo": "?piccolo flute",
    "flute": "?transverse flute",
    "recorder": "?recorder flute",
    "pan_flute": "?pan flute",
    "bottle": "?glass bottles",
    "shakuhachi": "?shakuhachi",
    "whistle": "?tin whistle",
    "ocarina": "?ocarina",
    # Synthesizers
    "minimoog": "?Minimoog",
    "prophet5": "?Sequential Circuits Prophet-5",
    "jupiter8": "?Roland Jupiter-8",
    "oberheim": "?Oberheim OB-Xa",
    "arp2600": "?ARP 2600",
    "korg_ms20": "?Korg MS-20",
    "juno": "?Roland Juno-106",
    "synth_modular": "?modular synthesizer",
    "synth_keyboard": "?synthesizer keyboard",
    "theremin": "?theremin",
    "calliope": "?steam calliope",
    "glass_harmonica": "?glass harmonica",
    "space": "?Milky Way night sky",
    "rain": "?rain drops window",
    "crystal": "?quartz crystal",
    "aurora": "?aurora borealis",
    "sunrise": "?sunrise sky",
    "bells": "?church bells",
    # Ethnic
    "sitar": "?sitar",
    "banjo": "?banjo",
    "shamisen": "?shamisen",
    "koto": "?koto instrument",
    "kalimba": "File:Simple kalimba.jpeg",
    "bagpipe": "File:Ally the Piper.jpg",
    "fiddle": "File:Fiddle Player - Le Vent du Nord (28194376948).jpg",
    "shehnai": "?intitle:shehnai",
    "balafon": "?balafon",
    # Percussion
    "tinkle_bell": "?sleigh bells",
    "agogo": "?agogô",
    "steel_drum": "?steelpan",
    "woodblock": "?wood block percussion",
    "castanets": "?castanets",
    "taiko": "?taiko drums",
    "toms": "?tom-tom drum",
    "synth_drum": "?Simmons electronic drums",
    "cymbal": "?crash cymbal",
    "tambourine": "?tambourine",
    "bass_drum": "?concert bass drum",
    "snare": "?snare drum",
    "finger_snap": "?finger snapping",
    # Drum kits
    "drum_kit": "?drum kit",
    "jazz_kit": "?jazz drum kit",
    "brush_kit": "?drum brushes",
    "rock_kit": "?rock drum kit stage",
    "tr808": "?Roland TR-808",
    "tr909": "?Roland TR-909",
    "tr707": "?Roland TR-707",
    "cr78": "?intitle:\"drum machine\"",
    "drum_machine": "?drum machine",
    "electronic_kit": "?electronic drum kit",
    "orchestra_perc": "?orchestral percussion",
    "ethnic_perc": "?intitle:djembe",
    "dj": "?DJ turntables",
    # Sound effects
    "fret_noise": "?guitar fretboard strings close-up",
    "breath": "?intitle:flautist",
    "seashore": "?ocean waves beach",
    "bird": "?intitle:Erithacus rubecula singing",
    "telephone": "?rotary dial telephone",
    "helicopter": "?intitle:helicopter intitle:flight",
    "applause": "?concert audience applause",
    "gunshot": "?intitle:starting intitle:pistol",
    "thunder": "?lightning storm",
    "wind": "?wind trees storm",
    "stream": "?mountain stream",
    "bubble": "?underwater bubbles",
    "heart": "?stethoscope",
    "footsteps": "?footprints sand",
    "car": "?car crash test",
    "siren": "?police car lights",
    "train": "?steam locomotive",
    "jet": "?jet airliner takeoff",
    "starship": "?space shuttle launch",
    "laser": "?laser beams",
    "explosion": "?fireworks",
    "punch": "?boxing gloves",
    "windchimes": "?wind chimes",
    "phono": "?gramophone record",
    "beep": "?intitle:Roland intitle:sequencer",
    "scratch": "?intitle:turntable vinyl record",
}

# General MIDI program (0-127) -> default key.
GM = [
    "grand_piano", "concert_grand", "upright_piano", "honky_tonk", "rhodes", "dx7", "harpsichord", "clavinet",
    "celesta", "glockenspiel", "music_box", "vibraphone", "marimba", "xylophone", "tubular_bells", "dulcimer",
    "hammond", "hammond", "hammond", "pipe_organ", "reed_organ", "accordion", "harmonica", "bandoneon",
    "nylon_guitar", "steel_guitar", "jazz_guitar", "electric_guitar", "electric_guitar", "les_paul", "guitar_amp", "electric_guitar",
    "upright_bass", "electric_bass", "electric_bass", "fretless_bass", "electric_bass", "electric_bass", "synth_bass", "minimoog",
    "violin", "viola", "cello", "contrabass", "string_section", "string_section", "harp", "timpani",
    "orchestra", "string_section", "string_machine", "string_machine", "choir", "choir", "juno", "orchestra",
    "trumpet", "trombone", "tuba", "muted_trumpet", "french_horn", "brass_section", "oberheim", "prophet5",
    "soprano_sax", "alto_sax", "tenor_sax", "baritone_sax", "oboe", "english_horn", "bassoon", "clarinet",
    "piccolo", "flute", "recorder", "pan_flute", "bottle", "shakuhachi", "whistle", "ocarina",
    "minimoog", "prophet5", "calliope", "korg_ms20", "les_paul", "singer", "jupiter8", "arp2600",
    "space", "juno", "oberheim", "choir", "glass_harmonica", "synth_modular", "aurora", "sunrise",
    "rain", "orchestra", "crystal", "space", "synth_keyboard", "theremin", "synth_modular", "space",
    "sitar", "banjo", "shamisen", "koto", "kalimba", "bagpipe", "fiddle", "shehnai",
    "tinkle_bell", "agogo", "steel_drum", "woodblock", "taiko", "toms", "synth_drum", "cymbal",
    "fret_noise", "breath", "seashore", "bird", "telephone", "helicopter", "applause", "gunshot",
]

# Name-based overrides (regex on preset name), checked before the GM table.
NAME_RULES = [
    (r"steinway", "steinway"),
    (r"chateau", "concert_grand"),
    (r"concert grand", "concert_grand"),
    (r"^warm pad$", "juno"),
    (r"yam|c5", "yamaha_grand"),
    (r"drum ?kit|drykit|acoustic_drykit", "drum_kit"),
    (r"12 string", "twelve_string"),
    (r"mandolin", "mandolin"),
    (r"barafon", "balafon"),
    (r"rotary", "rotary_organ"),
    (r"castanets", "castanets"),
    (r"tambourine", "tambourine"),
    (r"finger snaps", "finger_snap"),
    (r"concert bd", "bass_drum"),
    (r"808", "tr808"),
    (r"rash sd", "snare"),
    (r"choir", "choir"),
    (r"glock|music bell|org bell", "glockenspiel"),
    (r"(?-i:\bMG\b)", "minimoog"),
    (r"(?-i:\bOB\b)", "oberheim"),
    (r"(?-i:\bJP)", "jupiter8"),
    (r"(?-i:\bP5\b)", "prophet5"),
    (r"2600", "arp2600"),
    (r"(?-i:\bKG\b)", "korg_ms20"),
    (r"gr-300", "electric_guitar"),
    (r"acid bass", "synth_bass"),
    (r"rock rhythm|dist|power guitar", "les_paul"),
    (r"slap nz|string slap|pick scrape", "fret_noise"),
    (r"impact hit|euro hit", "orchestra"),
    (r"^rain", "rain"), (r"thunder", "thunder"), (r"^wind$", "wind"),
    (r"windchimes", "windchimes"), (r"stream", "stream"), (r"bubble", "bubble"),
    (r"bird", "bird"), (r"scratch", "scratch"), (r"phono", "phono"),
    (r"mc-500", "beep"), (r"car-crash", "car"), (r"siren", "siren"),
    (r"train", "train"), (r"jetplane", "jet"), (r"starship", "starship"),
    (r"heart", "heart"), (r"footsteps", "footsteps"), (r"punch", "punch"),
    (r"laser", "laser"), (r"explosion", "explosion"), (r"sine perc", "synth_drum"),
    (r"multi wind", "clarinet"), (r"hard fm", "dx7"), (r"octave brass", "brass_section"),
]

DRUM_RULES = [
    (r"808", "tr808"), (r"909", "tr909"), (r"707", "tr707"), (r"cr-78", "cr78"),
    (r"jazz", "jazz_kit"), (r"brush", "brush_kit"), (r"power|room", "rock_kit"),
    (r"electronic|techno|dance|house|jungle|hip hop", "electronic_kit"),
    (r"orchestra", "orchestra_perc"), (r"ethnic", "ethnic_perc"),
    (r"taiko", "taiko"), (r"kick", "snare"), (r"sfx", "dj"),
]

# Images for the SoundFont covers (file stem -> key); default: key of the first preset.
COVERS = {
    "SGM-v2.01-YamahaGrand-Guit-Bass-v2.7": "orchestra",
    "4U-Yamaha-Concert-Chateau-Pianos-v1.3": "concert_grand",
    "PNS Drum Kit": "drum_kit",
}


def preset_key(bank, program, name):
    if bank >= 127 or re.search(r"drum ?kit|drykit", name, re.I):
        for pat, key in DRUM_RULES:
            if re.search(pat, name, re.I):
                return key
        return "drum_kit"
    for pat, key in NAME_RULES:
        if re.search(pat, name, re.I):
            return key
    return GM[program % 128]


# --- Commons access -------------------------------------------------------

def api(**params):
    params.update(format="json", formatversion="2")
    url = API + "?" + urllib.parse.urlencode(params)
    for attempt in range(5):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(req, timeout=30) as r:
                return json.load(r)
        except Exception as e:  # noqa: BLE001
            backoff(e, attempt)
            last = e
    raise last


def backoff(err, attempt):
    """Sleep before a retry; Commons answers 429 when we are too fast."""
    wait = 3 + attempt * 5
    if isinstance(err, urllib.error.HTTPError) and err.code == 429:
        try:
            wait = max(int(err.headers.get("Retry-After", 0)), 20 + attempt * 20)
        except ValueError:
            wait = 20 + attempt * 20
    time.sleep(wait)


def strip_html(s):
    s = re.sub(r"<[^>]+>", "", s or "")
    return html.unescape(s).strip()


def info_props():
    return dict(prop="imageinfo", iiprop="url|size|mime|extmetadata", iiurlwidth="960",
                iiextmetadatafilter="LicenseShortName|Artist|Credit|UsageTerms")


def is_usable(page, strict=True):
    ii = (page.get("imageinfo") or [{}])[0]
    if ii.get("mime") not in ("image/jpeg", "image/png", "image/webp", "image/tiff"):
        return False
    lic = strip_html(ii.get("extmetadata", {}).get("LicenseShortName", {}).get("value", ""))
    if not FREE_LICENSES.search(lic):
        return False
    w, h = ii.get("width", 0), ii.get("height", 0)
    if not strict:
        return w >= 400 and h >= 260
    return w >= 800 and 1.05 <= w / max(h, 1) <= 2.4


def resolve(spec):
    """Return the Commons page dict for a pinned title or a search query."""
    if spec.startswith("File:"):
        pages = api(action="query", titles=spec, **info_props())["query"]["pages"]
        page = pages[0]
        if "imageinfo" not in page:
            raise LookupError(f"{spec}: not found on Commons")
        return page
    if spec.startswith("Category:"):
        res = api(action="query", generator="categorymembers", gcmtitle=spec,
                  gcmtype="file", gcmlimit="50", **info_props())
        pages = res.get("query", {}).get("pages", [])
        for strict in (True, False):
            for p in pages:
                if is_usable(p, strict):
                    return p
        raise LookupError(f"no usable file in {spec}")
    query = spec.lstrip("?")
    res = api(action="query", generator="search", gsrnamespace="6", gsrlimit="25",
              gsrsearch=f"{query} filetype:bitmap", **info_props())
    pages = sorted(res.get("query", {}).get("pages", []), key=lambda p: p.get("index", 0))
    for strict in (True, False):
        for p in pages:
            if is_usable(p, strict):
                return p
    raise LookupError(f"no usable Commons result for '{query}'")


def download(url):
    for attempt in range(5):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(req, timeout=60) as r:
                return r.read()
        except Exception as e:  # noqa: BLE001
            backoff(e, attempt)
            last = e
    raise last


def to_jpeg(data, target):
    with Image.open(io.BytesIO(data)) as im:
        im = ImageOps.exif_transpose(im)
        if im.mode in ("RGBA", "LA", "P"):
            im = im.convert("RGBA")
            bg = Image.new("RGB", im.size, (255, 255, 255))
            bg.paste(im, mask=im.split()[-1])
            im = bg
        im = ImageOps.fit(im.convert("RGB"), SIZE, Image.LANCZOS, centering=(0.5, 0.5))
        im.save(target, "JPEG", quality=85, optimize=True, progressive=True)


def has_image(directory, stem):
    """True if a picture `<stem>.<jpg|jpeg|png|webp>` (any case) exists, like the app checks."""
    return any((directory / f"{stem}.{e}").is_file()
               for ext in ("jpg", "jpeg", "png", "webp") for e in (ext, ext.upper()))


def fetch_key(key, cache, sources):
    target = cache / f"{key}.jpg"
    if target.exists() and key in sources:
        return target
    page = resolve(IMAGES[key])
    ii = page["imageinfo"][0]
    meta = ii.get("extmetadata", {})
    to_jpeg(download(ii.get("thumburl") or ii["url"]), target)
    sources[key] = {
        "title": page["title"],
        "page": ii.get("descriptionurl"),
        "author": strip_html(meta.get("Artist", {}).get("value", "")) or "unknown",
        "license": strip_html(meta.get("LicenseShortName", {}).get("value", "")),
    }
    print(f"  fetched {key}: {page['title']}")
    time.sleep(1.5)  # be polite to the Commons API
    return target


# --- main -----------------------------------------------------------------

def main():
    argv = sys.argv[1:]
    force = "--force" in argv
    refetch = set()
    if "--refetch" in argv:
        refetch = set(argv[argv.index("--refetch") + 1:])
        argv = argv[:argv.index("--refetch")]
    args = [a for a in argv if not a.startswith("--")]
    root = Path(args[0] if args else "soundfonts")
    cache = root / ".image-cache"
    cache.mkdir(parents=True, exist_ok=True)
    src_file = cache / "sources.json"
    sources = json.loads(src_file.read_text()) if src_file.exists() else {}
    for k in refetch:
        sources.pop(k, None)
        (cache / f"{k}.jpg").unlink(missing_ok=True)
        force = True

    def save_sources():
        src_file.write_text(json.dumps(sources, indent=2, ensure_ascii=False))

    fonts = sorted(p for p in root.iterdir() if p.is_file() and p.suffix.lower() == ".sf2")
    used, missing, written = {}, [], 0
    for sf in fonts:
        out_dir = root / sf.stem
        out_dir.mkdir(exist_ok=True)
        presets = sorted(read_presets(sf))
        print(f"{sf.name}: {len(presets)} presets")
        jobs = [(out_dir / f"{b:03d}-{p:03d}.jpg", preset_key(b, p, n), f"{sf.stem}: {b:03d}-{p:03d} {n}")
                for b, p, n in presets]
        cover_key = COVERS.get(sf.stem) or (jobs[0][1] if jobs else "grand_piano")
        jobs.append((root / f"{sf.stem}.jpg", cover_key, f"{sf.stem}: cover"))
        for target, key, label in jobs:
            used.setdefault(key, []).append(label)
            if has_image(target.parent, target.stem) and not force:
                continue
            try:
                img = fetch_key(key, cache, sources)
            except Exception as e:  # noqa: BLE001
                missing.append(f"{label} ({key}): {e}")
                print(f"  MISSING {label}: {e}", file=sys.stderr)
                continue
            finally:
                save_sources()
            target.write_bytes(img.read_bytes())
            written += 1

    write_credits(root / "IMAGE_CREDITS.md", sources, used)
    print(f"images written: {written}, distinct photos: {len([k for k in used if k in sources])}, missing: {len(missing)}")
    for m in missing:
        print("  missing:", m)


def write_credits(path, sources, used):
    lines = [
        "# Image credits",
        "",
        "Instrument photos used for the SoundFont presets and covers. All images come from",
        "[Wikimedia Commons](https://commons.wikimedia.org/) and were resized/cropped to 480x320.",
        "Generated by `tools/fetch_instrument_images.py`.",
        "",
        "| Image | Source | Author | License | Used for |",
        "|---|---|---|---|---|",
    ]
    for key in sorted(sources):
        if key not in used:
            continue
        s = sources[key]
        n = len(used[key])
        usage = used[key][0] + (f" (+{n - 1} more)" if n > 1 else "")
        author = s["author"].replace("|", "/").replace("\n", " ")[:120]
        title = s["title"].replace("|", "/")
        lines.append(f"| `{key}.jpg` | [{title}]({s['page']}) | {author} | {s['license']} | {usage} |")
    path.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
