// The playable piano in the header: a small version of Klimpa's play page.
"use strict";

// ---------------------------------------------------------------- chords (see src/chord.rs)

const NAMES = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
const CHORDS = [
  [[0, 4, 7], ""], [[0, 3, 7], "m"], [[0, 4, 7, 10], "7"], [[0, 4, 7, 11], "maj7"], [[0, 3, 7, 10], "m7"],
  [[0, 5, 7], "sus4"], [[0, 2, 7], "sus2"], [[0, 3, 6], "dim"], [[0, 4, 8], "aug"], [[0, 4, 7, 9], "6"],
  [[0, 3, 7, 9], "m6"], [[0, 3, 6, 10], "m7♭5"], [[0, 3, 6, 9], "dim7"], [[0, 2, 4, 7], "add9"],
  [[0, 2, 4, 7, 10], "9"], [[0, 2, 4, 7, 11], "maj9"], [[0, 2, 3, 7, 10], "m9"], [[0, 7], "5"],
];

/** [root, suffix] of the chord, or the name of a single note. */
function nameOf(notes) {
  const bass = Math.min(...notes) % 12;
  const pitches = new Set(notes.map((n) => n % 12));
  if (pitches.size === 1) return [NAMES[bass], ""];
  let best = null;
  for (const root of pitches) {
    const key = [...pitches].map((p) => (p - root + 12) % 12).sort((a, b) => a - b).join();
    const prio = CHORDS.findIndex(([intervals]) => intervals.join() === key);
    const score = 100 - prio + (root === bass ? 50 : 0);
    if (prio >= 0 && (!best || score > best.score)) best = { score, root, suffix: CHORDS[prio][1] };
  }
  if (!best) return ["", ""];
  return [NAMES[best.root], best.suffix + (best.root === bass ? "" : "/" + NAMES[bass])];
}

/** Five neighbouring keys at once: that must be a cat. */
function isCat(notes) {
  let run = 1;
  const sorted = [...notes].sort((a, b) => a - b);
  return sorted.some((n, i) => (run = i && n - sorted[i - 1] <= 2 ? run + 1 : 1) >= 5);
}

// ---------------------------------------------------------------- sound

let audio, output, wave;
const voices = new Map();

function startSound(note) {
  if (!audio) {
    audio = new AudioContext();
    output = audio.createDynamicsCompressor();
    output.connect(audio.destination);
    const partials = [0, 1, 0.42, 0.2, 0.12, 0.07, 0.045, 0.02, 0.012];
    wave = audio.createPeriodicWave(new Float32Array(partials.length), new Float32Array(partials));
  }
  audio.resume();
  stopSound(note);
  const now = audio.currentTime;
  const frequency = 440 * 2 ** ((note - 69) / 12);
  const gain = audio.createGain();
  const filter = audio.createBiquadFilter();
  filter.type = "lowpass";
  filter.frequency.setValueAtTime(frequency * 9, now);
  filter.frequency.exponentialRampToValueAtTime(frequency * 2, now + 1.2);
  gain.gain.setValueAtTime(0.0001, now);
  gain.gain.exponentialRampToValueAtTime(0.26, now + 0.006);
  gain.gain.exponentialRampToValueAtTime(0.09, now + 0.35);
  gain.gain.exponentialRampToValueAtTime(0.0001, now + 4.5 - (note - 48) / 18);
  const strings = [-2, 2].map((detune) => {
    const string = audio.createOscillator();
    string.setPeriodicWave(wave);
    string.frequency.value = frequency;
    string.detune.value = detune;
    string.connect(filter);
    string.start(now);
    string.stop(now + 5);
    return string;
  });
  filter.connect(gain).connect(output);
  voices.set(note, { gain, strings });
}

function stopSound(note) {
  const voice = voices.get(note);
  if (!voice) return;
  voices.delete(note);
  const now = audio.currentTime;
  voice.gain.gain.cancelScheduledValues(now);
  voice.gain.gain.setTargetAtTime(0, now, 0.12);
  voice.strings.forEach((s) => s.stop(now + 0.8));
}

// ---------------------------------------------------------------- staff

const SVG = "http://www.w3.org/2000/svg";
const staff = document.getElementById("staff");
const chordText = document.getElementById("chord");
// Letter (C = 0) and accidental of the twelve notes, as in NAMES.
const SPELLING = [[0], [0, "♯"], [1], [2, "♭"], [2], [3], [3, "♯"], [4], [5, "♭"], [5], [6, "♭"], [6]];
const TOP = 43; // highest and lowest step shown; middle C is 28
const BOTTOM = 17;
let columns = [[57, 64, 69, 72], [53, 65, 69, 72], [48, 64, 67, 72], [55, 62, 65, 71]].map((notes) => ({ notes }));
let svg, gap, cat;

const stepOf = (note) => (Math.floor(note / 12) - 1) * 7 + SPELLING[note % 12][0];
const y = (step) => ((TOP - step) * gap) / 2;

function add(parent, tag, attributes, text) {
  const element = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attributes)) element.setAttribute(k, v);
  if (text) element.textContent = text;
  return parent.appendChild(element);
}

/** Everything that depends on the size of the window. */
function drawStaff() {
  const width = staff.clientWidth;
  gap = Math.max(8, Math.min(15, width / 90, innerHeight / 58));
  staff.replaceChildren();
  svg = add(staff, "svg", { height: y(BOTTOM) });
  for (const step of [18, 20, 22, 24, 26, 30, 32, 34, 36, 38]) {
    add(svg, "rect", { x: 0, y: Math.round(y(step)), width, height: 1, fill: "#8a93a8", opacity: 0.75 });
  }
  const left = parseFloat(getComputedStyle(document.querySelector(".bar")).paddingLeft);
  add(svg, "image", { href: "img/clef-treble.svg", x: left, y: y(38) - 1.44 * gap, width: 2.47 * gap, height: 7 * gap });
  add(svg, "image", { href: "img/clef-bass.svg", x: left, y: y(26), width: 2.79 * gap, height: 3.22 * gap });
  columns.forEach((c) => (c.element = null));
  drawColumns();
  const size = 11 * gap;
  cat = add(svg, "image", { class: "cat", href: "img/cat.svg", width: size, height: (size * 97) / 148, x: chordText.offsetLeft, y: y(38) - (size * 82) / 148 });
}

function drawNotes(group, notes, color) {
  group.replaceChildren();
  let last = -9;
  let shifted = false;
  for (const note of [...notes].sort((a, b) => a - b)) {
    const step = stepOf(note);
    shifted = step - last === 1 && !shifted;
    last = step;
    const x = shifted ? 1.25 * gap : 0;
    for (let l = 40; l <= step; l += 2) add(group, "rect", { x: -gap, y: y(l), width: 2 * gap, height: 1, fill: "#8a93a8" });
    if (step === 28) add(group, "rect", { x: -gap, y: y(28), width: 2 * gap, height: 1, fill: "#8a93a8" });
    add(group, "ellipse", { rx: 0.68 * gap, ry: 0.47 * gap, fill: color, transform: `translate(${x} ${y(step)}) rotate(-18)` });
    const accidental = SPELLING[note % 12][1];
    if (accidental) add(group, "text", { x: -2.1 * gap, y: y(step) + 0.6 * gap, "font-size": 1.9 * gap, fill: color }, accidental);
  }
}

function drawColumns() {
  // The current notes stand below the chord name, the earlier ones move to the left.
  const wide = staff.clientWidth > 640;
  const now = wide ? chordText.offsetLeft + 1.2 * gap : staff.clientWidth * 0.72;
  const distance = (wide ? 10 : 8) * gap;
  const clefs = svg.querySelector("image").x.baseVal.value + 5 * gap;
  columns = columns.slice(-16);
  columns.forEach((column, i) => {
    const age = columns.length - 1 - i;
    const x = now - age * distance;
    if (!column.element) column.element = add(svg, "g", { class: "col" });
    column.element.style.transform = `translateX(${x}px)`;
    column.element.style.visibility = x > clefs ? "visible" : "hidden";
    drawNotes(column.element, column.notes, age ? "#eef1f8" : "#f5a524");
  });
}

function showChord(notes) {
  const [root, suffix] = nameOf(notes);
  const big = document.createElement("b");
  const small = document.createElement("span");
  big.textContent = root;
  small.textContent = suffix;
  chordText.replaceChildren(big, small);
  // Long names get smaller.
  chordText.style.fontSize = "";
  const room = innerWidth - chordText.getBoundingClientRect().left - 16;
  const size = parseFloat(getComputedStyle(chordText).fontSize);
  const needed = small.getBoundingClientRect().right - big.getBoundingClientRect().left;
  if (needed > room) chordText.style.fontSize = `${(size * room) / needed}px`;
}

// ---------------------------------------------------------------- keys

const keys = document.getElementById("keys");
const LETTERS = ["KeyA", "KeyW", "KeyS", "KeyE", "KeyD", "KeyF", "KeyT", "KeyG", "KeyY", "KeyH", "KeyU", "KeyJ", "KeyK", "KeyO", "KeyL"];
const LABELS = { 0: "A", 2: "S", 4: "D", 5: "F", 7: "G", 9: "H", 11: "J", 12: "K", 14: "L" };
const isBlack = (note) => [1, 3, 6, 8, 10].includes(note % 12);
const held = new Map(); // note -> number of fingers on it
const elements = new Map();
let struck = []; // [note, time] of the current column
let untouched = true;

function drawKeys() {
  const [low, high] = innerWidth > 900 ? [48, 84] : innerWidth > 560 ? [53, 79] : [60, 76];
  const notes = Array.from({ length: high - low + 1 }, (_, i) => low + i);
  const width = 100 / notes.filter((n) => !isBlack(n)).length;
  keys.replaceChildren();
  elements.clear();
  let white = 0;
  for (const note of notes) {
    const key = document.createElement("i");
    key.dataset.note = note;
    if (isBlack(note)) {
      key.className = "black";
      key.style.cssText = `left:${(white - 0.31) * width}%;width:${0.62 * width}%`;
    } else {
      key.style.cssText = `left:${white++ * width}%;width:calc(${width}% - 1.5px)`;
      if (LABELS[note - 60]) key.dataset.label = LABELS[note - 60];
    }
    elements.set(note, keys.appendChild(key));
  }
  if (untouched) columns.at(-1).notes.forEach((n) => elements.get(n)?.classList.add("on"));
}

function press(note) {
  held.set(note, (held.get(note) || 0) + 1);
  if (held.get(note) > 1) return;
  if (untouched) {
    untouched = false;
    elements.forEach((key) => key.classList.remove("on"));
    document.getElementById("hint").textContent = matchMedia("(hover: none)").matches ? "Try three keys at once." : "Try three keys at once, for example A, D and G on your keyboard.";
  }
  startSound(note);
  elements.get(note)?.classList.add("on");
  const now = performance.now();
  // Keys played one after the other with the mouse still make a chord.
  const current = struck.length && now - struck.at(-1)[1] < 900 && struck.length < 6;
  if (!current || struck.some(([n]) => n === note)) {
    struck = [...held.keys()].filter((n) => n !== note).map((n) => [n, now]);
    columns.push({});
  }
  struck.push([note, now]);
  const notes = struck.map(([n]) => n);
  columns.at(-1).notes = notes;
  drawColumns();
  const paw = isCat(held.keys()) || isCat(struck.filter(([, t]) => now - t < 350).map(([n]) => n));
  if (paw) {
    chordText.replaceChildren();
    cat.classList.add("on");
    clearTimeout(cat.timer);
    cat.timer = setTimeout(() => cat.classList.remove("on"), 2500);
  } else {
    cat.classList.remove("on");
    showChord(notes);
  }
}

function release(note) {
  if (!held.has(note)) return;
  const fingers = held.get(note) - 1;
  if (fingers) return void held.set(note, fingers);
  held.delete(note);
  stopSound(note);
  elements.get(note)?.classList.remove("on");
}

const fingers = new Map(); // pointer -> note
function move(event, down) {
  if (!down && !fingers.has(event.pointerId)) return;
  const note = Number(document.elementFromPoint(event.clientX, event.clientY)?.dataset.note) || null;
  const before = fingers.get(event.pointerId);
  if (note === before) return;
  if (before) release(before);
  fingers.set(event.pointerId, note);
  if (note) press(note);
}
function lift(event) {
  const note = fingers.get(event.pointerId);
  fingers.delete(event.pointerId);
  if (note) release(note);
}
keys.addEventListener("pointerdown", (event) => {
  if (event.button) return;
  event.preventDefault();
  move(event, true);
});
addEventListener("pointermove", (event) => move(event, false));
addEventListener("pointerup", lift);
addEventListener("pointercancel", lift);

const typed = new Map();
addEventListener("keydown", (event) => {
  const i = LETTERS.indexOf(event.code);
  if (i < 0 || event.repeat || event.ctrlKey || event.metaKey || event.altKey || event.target.closest("input, textarea")) return;
  typed.set(event.code, 60 + i);
  press(60 + i);
});
addEventListener("keyup", (event) => {
  if (typed.has(event.code)) release(typed.get(event.code));
  typed.delete(event.code);
});
addEventListener("blur", () => {
  [...held.keys()].forEach((note) => {
    held.set(note, 1);
    release(note);
  });
  typed.clear();
  fingers.clear();
});

let lastWidth = 0;
function layout() {
  // Phones change the height while scrolling.
  if (innerWidth === lastWidth) return;
  lastWidth = innerWidth;
  drawStaff();
  drawKeys();
}
addEventListener("resize", layout);
layout();
document.fonts.ready.then(drawStaff);

// ---------------------------------------------------------------- copy buttons

for (const pre of document.querySelectorAll("pre")) {
  const box = document.createElement("div");
  const button = document.createElement("button");
  box.className = `code ${pre.className}`;
  pre.className = "";
  button.className = "copy";
  button.type = "button";
  button.textContent = "Copy";
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(pre.textContent);
      button.textContent = "Copied";
    } catch {
      getSelection().selectAllChildren(pre);
      button.textContent = "Selected";
    }
    setTimeout(() => (button.textContent = "Copy"), 1600);
  });
  pre.replaceWith(box);
  box.append(pre, button);
}
