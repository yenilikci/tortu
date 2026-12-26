import {
  MEANING, Picture, cloud, drawAnimal, halfHeight, lengthOf, paintBubbles, paintFloor, paintWater, speciesOf, water,
} from './aquarium.js';

const MB = 1e6;
const GB = 1e9;
const { sin, max, min, abs, sign } = Math;
const $ = (id) => document.getElementById(id);
const mix = (a, b, share) => a.map((value, index) => value + (b[index] - value) * share);

const size = (bytes) => (bytes >= GB ? `${(bytes / GB).toFixed(1)} GB` : `${(bytes / MB).toFixed(bytes < 10 * MB ? 1 : 0)} MB`);
/** From 75% on, a fuller disk makes the water murkier. */
const murkOf = (full) => max(0, full - 75) / 25;

/* The animals of the page. `at` is the place in the zone, from 0 to 1. */

const ANIMALS = [
  // zone, place, x, kind, bytes, name, growth, direction, leftmost place on a wide page,
  // place on a narrow page, or null. Animals without a name are only on wide pages.
  [0, 0.2, 0.2, 'turtle', 180 * MB, 'side-projects/', 18, 1, 0, 0.13],
  [0, 0.76, 0.74, 'tang', 10.4 * GB, 'call-me-ishmael.iso', 0, -1, 0.48, 0.28],
  [0, 0.18, 0.62, 'tang', 840 * MB, 'just-keep-swimming.mp4', 29.4, 1, 0, 0.96],
  [0, 0.45, 0.88, 'goldfish', 150 * MB, 'memory-leak.sqlite', 15, -1, 0.72, null],
  [0, 0.12, 0.92, 'angelfish', 24 * MB],
  [0, 0.16, 0.42, 'tetra', 2 * MB],
  [0, 0.19, 0.39, 'tetra', 2 * MB],
  [0, 0.14, 0.37, 'tetra', 1 * MB],
  [1, 0.07, 0.75, 'tang', 2.6 * GB, 'great-white-wedding.mp4', 364, -1],
  [1, 0.9, 0.3, 'turtle', 390 * MB, 'node_modules/', 11.8, 1],
  [1, 0.93, 0.7, 'pufferfish', 310 * MB],
  [1, 0.12, 0.5, 'clownfish', 40 * MB],
  [2, 0.1, 0.78, 'turtle', 900 * MB, 'slow-and-steady/', 0, -1],
  [2, 0.2, 0.7, 'goldfish', 95 * MB],
  [2, 0.24, 0.88, 'pufferfish', 700 * MB, 'short-term-memory.bin', 0, -1],
  [2, 0.42, 0.35, 'angelfish', 66 * MB],
  [2, 0.95, 0.55, 'clownfish', 130 * MB],
  [3, 0.08, 0.72, 'oldTurtle', 600 * MB, 'good-old-days/', 0, 1],
  [3, 0.72, 0.82, 'oldTurtle', 75 * MB],
  [3, 0.93, 0.62, 'skeleton', 510 * MB, 'fossil-record.db'],
  [4, 0.36, 0.78, 'oldTurtle', 95 * MB],
  [4, 0.6, 0.62, 'skeleton', 14 * GB, 'sunken-treasure.zip'],
];

const sea = new Picture($('sea'));
const zones = [...document.querySelectorAll('[data-zone]')];
const calm = matchMedia('(prefers-reduced-motion: reduce)');
let paused = calm.matches;
let murk = 0;
let time = 40;
let cell = 5;
let ground = 100;
/** The bar at the top covers this much of the page, so the surface is below it. */
let bar = 0;

const swimmers = ANIMALS.map(([zone, at, x, kind, bytes, name, growth, way, from = 0, narrow = at], index) => {
  const isFolder = /turtle/i.test(kind);
  const species = kind === 'skeleton' || kind === 'oldTurtle' ? kind : speciesOf(kind, bytes, false);
  let label = null;
  if (name) {
    label = document.createElement('p');
    label.className = 'name';
    label.append(name);
    const amount = document.createElement('b');
    amount.textContent = size(bytes);
    label.append(amount);
    if (growth) {
      const change = document.createElement('i');
      change.textContent = `+${growth.toFixed(1)} MB`;
      label.append(change);
    }
    $('names').append(label);
  }
  return {
    zone, at, x, species, label, index, from, narrow,
    way: way ?? (index % 2 ? 1 : -1),
    facing: way ?? (index % 2 ? 1 : -1),
    phase: index * 1.7,
    girth: growth ? 1.2 : 1,
    length: lengthOf(bytes, isFolder),
    speed: 0.7 + ((index * 37) % 10) / 14,
  };
});

/** The rows of the page where a section starts, and how high it is. */
let places = [];
function measure() {
  cell = innerWidth < 600 ? 4 : 5;
  sea.resize(innerWidth, innerHeight, cell);
  const row = cell * 4;
  bar = document.querySelector('header').offsetHeight;
  places = zones.map((zone) => {
    const box = zone.getBoundingClientRect();
    return { top: (box.top + scrollY - bar) / row, rows: box.height / row };
  });
  const last = places.at(-1);
  ground = last.top + last.rows - 7;
}

function swim(step) {
  time += step;
  const pace = 1 - 0.5 * murk;
  for (const one of swimmers) {
    if (one.species === 'skeleton') continue;
    const half = one.length / 2 / sea.columns;
    one.x += (one.way * one.speed * pace * step) / sea.columns;
    if (one.x > 1 - half * 0.6) one.way = -1;
    if (one.x < (innerWidth > 960 ? one.from : 0) + half * 0.6) one.way = 1;
    one.facing += sign(one.way - one.facing) * min(abs(one.way - one.facing), step * 1.6);
    one.phase += step * (2.4 + one.speed) * pace;
  }
}

function paint() {
  const row = cell * 4;
  sea.top = (scrollY - bar) / row;
  const light = Math.floor(time * 3) / 3;
  paintWater(sea, { ground, time: light, hills: 45 });
  if (sea.top + sea.rows > ground - 36) paintFloor(sea, { ground, time });
  cloud(sea, { ground, murk });
  paintBubbles(sea, { ground, time });
  const isNarrow = innerWidth < 600;
  for (const swimmer of swimmers) {
    if (isNarrow && (!swimmer.label || swimmer.narrow === null)) {
      if (swimmer.label) swimmer.label.hidden = true;
      continue;
    }
    const one = isNarrow ? { ...swimmer, at: swimmer.narrow, length: swimmer.length * 0.8 } : swimmer;
    const place = places[one.zone];
    const isBones = one.species === 'skeleton';
    const y = place.top + one.at * place.rows + (isBones ? 0 : 0.35 * sin(time * 0.5 + one.index));
    const high = one.length * 0.3 + 2;
    const isSeen = y > sea.top - high && y < sea.top + sea.rows + high;
    if (one.label) one.label.hidden = !isSeen;
    if (!isSeen) continue;
    const x = one.x * sea.columns;
    const depth = y / ground;
    const veil = water(depth, murk);
    const blur = 0.02 + 0.08 * depth + 0.22 * murk;
    drawAnimal(sea, one.species, { ...one, x, y }, (color) => mix(color, veil, blur));
    if (one.label) {
      const below = (y - sea.top + one.length * one.girth * halfHeight(one.species) / 2 + 0.5) * row;
      const left = min(max(0, x * cell * 2 - one.label.offsetWidth / 2), innerWidth - one.label.offsetWidth);
      one.label.style.transform = `translate(${Math.round(left)}px, ${Math.round(below)}px)`;
    }
  }
  sea.show();
}

/* Make a fish */

const NAMES = {
  tang: 'just-keep-swimming.mp4', angelfish: 'sunset-no-filter.heic', clownfish: 'paper-trail.pdf',
  tetra: 'spaghetti.rs', pufferfish: 'sunken-treasure.zip', goldfish: 'memory-leak.sqlite', turtle: 'side-projects/',
};
const tank = new Picture($('tank'));
const lab = { y: 0, phase: 0, x: 0, way: 1, facing: 1, length: 8 };

function readLab() {
  const form = $('lab');
  const kind = form.elements.kind.value;
  const bytes = MB * 10 ** ((form.elements.size.value / 1000) * 4.3);
  const age = (form.elements.age.value / 1000) * 4;
  const isOld = age >= 3;
  const ages = [
    () => 'today',
    () => `${Math.max(1, Math.round((age - 1) * 29))} days ago`,
    () => `${Math.max(1, Math.round((age - 2) * 11))} months ago`,
    () => `${(1 + (age - 3) * 3).toFixed(0)} years ago`,
  ];
  let when = ages[min(3, Math.floor(age))]();
  if (when.startsWith('1 ')) when = when.replace('s ago', ' ago');
  const species = speciesOf(kind, bytes, isOld);
  return { kind, bytes, age, when, species, length: lengthOf(bytes, kind === 'turtle') };
}

function describe() {
  const now = readLab();
  $('size-text').textContent = size(now.bytes);
  $('lab-size').textContent = size(now.bytes);
  $('age-text').textContent = now.when;
  if ($('lab-meaning').textContent !== MEANING[now.species]) $('lab-meaning').textContent = MEANING[now.species];
  const amount = document.createElement('b');
  amount.textContent = size(now.bytes);
  $('lab-name').replaceChildren(NAMES[now.kind], amount);
}

function paintTank(step) {
  const box = $('tank').parentElement;
  const near = box.getBoundingClientRect();
  if (near.bottom < 0 || near.top > innerHeight) return;
  const width = box.clientWidth;
  const small = width < 520 ? 4 : 5;
  tank.resize(width, box.clientHeight, small);
  const now = readLab();
  const target = 2.4 + (min(now.age, 3.8) / 4) * (tank.rows - 4);
  const ease = step ? min(1, step * 4) : 1;
  lab.y = lab.y ? lab.y + (target - lab.y) * ease : target;
  lab.length += (min(now.length, tank.columns * 0.86) - lab.length) * ease;
  lab.phase += step * 3;
  const edge = max(0, tank.columns / 2 - lab.length * 0.55);
  if (now.species !== 'skeleton') lab.x += lab.way * step * 1.6;
  if (abs(lab.x) > edge) { lab.x = sign(lab.x) * edge; lab.way = -sign(lab.x); }
  lab.facing += sign(lab.way - lab.facing) * min(abs(lab.way - lab.facing), step * 1.6);
  paintWater(tank, { ground: tank.rows, time: Math.floor(time * 3) / 3 });
  cloud(tank, { ground: tank.rows, murk });
  const x = tank.columns / 2 + lab.x;
  drawAnimal(tank, now.species, { ...lab, x, y: lab.y });
  tank.show();
  const label = $('lab-name');
  const below = min((lab.y + lab.length * halfHeight(now.species) / 2 + 0.5) * small * 4, box.clientHeight - label.offsetHeight);
  const left = min(max(0, x * small * 2 - label.offsetWidth / 2), width - label.offsetWidth);
  label.style.transform = `translate(${Math.round(left)}px, ${Math.round(below)}px)`;
}

/* The clock */

let before = 0;
let isAsked = false;
function frame(now) {
  isAsked = false;
  // 24 pictures a second are enough for animals made of blocks.
  const passed = (now - before) / 1000;
  if (paused || passed > 0.04) {
    const step = paused ? 0 : min(passed, 0.1);
    before = now;
    if (step) swim(step);
    paint();
    paintTank(step);
  }
  if (!paused) ask();
}
function ask() {
  if (!isAsked) {
    isAsked = true;
    requestAnimationFrame(frame);
  }
}

const button = $('pause');
function setPaused(value) {
  paused = value;
  button.textContent = paused ? 'Play' : 'Pause';
  ask();
}
button.hidden = false;
button.addEventListener('click', () => setPaused(!paused));
calm.addEventListener('change', () => setPaused(calm.matches));

$('lab').addEventListener('input', () => { describe(); ask(); });
$('full').addEventListener('input', ({ target }) => {
  murk = murkOf(Number(target.value));
  $('full-text').textContent = `${target.value}%`;
  ask();
});
for (const copy of document.querySelectorAll('[data-copy]')) {
  copy.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(copy.dataset.copy);
      copy.textContent = 'Copied';
    } catch {
      copy.textContent = 'Select it';
      getSelection().selectAllChildren(copy.previousElementSibling);
    }
    setTimeout(() => { copy.textContent = 'Copy'; }, 2000);
  });
}

new ResizeObserver(() => { measure(); ask(); }).observe(document.body);
addEventListener('resize', () => { measure(); ask(); });
addEventListener('scroll', ask, { passive: true });
$('full').dispatchEvent(new Event('input'));
measure();
describe();
setPaused(paused);
