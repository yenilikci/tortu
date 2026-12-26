// The water behind the page. The animals and the scenery use the formulas of
// src/animal.rs and src/scene.rs, so they look like the ones in the terminal.
// One column is two cells wide and one row is four cells high, as in the app.

const { sin, cos, hypot, abs, floor, min, max, PI } = Math;
const clamp = (x, low, high) => min(high, max(low, x));
const wrap = (x, by) => ((x % by) + by) % by;
const mix = (a, b, share) => {
  const s = clamp(share, 0, 1);
  return [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, a[2] + (b[2] - a[2]) * s];
};
const lighten = (color, share) => mix(color, [255, 255, 255], share);
const darken = (color, share) => mix(color, [0, 4, 12], share);
const share = (seed) => wrap(sin(seed * 127.1 + 11.7) * 43758.5453, 1);

/* Animals */

const BONE = [226, 222, 200];
const EYE = [250, 250, 245];
const PUPIL = [8, 10, 18];
const GIGABYTE = 1e9;

const fin = (start, end, height) => ({ start, end, height });
const fish = {
  back: [214, 70, 24], side: [255, 140, 40], belly: [255, 214, 130], fin: [255, 110, 50],
  height: 0.17, front: 1.15, blunt: 0.7, tail: 0.17, fork: 0.7,
  dorsal: fin(-0.18, 0.16, 0.08), ventral: fin(-0.16, 0.02, 0.06), pattern: 'scales',
};
const LOOKS = {
  goldfish: fish,
  angelfish: {
    ...fish, back: [250, 196, 60], side: [255, 232, 150], belly: [255, 250, 225], fin: [250, 180, 70],
    height: 0.25, front: 1.1, dorsal: fin(-0.3, 0.22, 0.2), ventral: fin(-0.3, 0.16, 0.2),
    tail: 0.15, fork: 0.3, pattern: 'bars',
  },
  tang: {
    ...fish, back: [24, 60, 190], side: [46, 110, 246], belly: [80, 160, 255], fin: [255, 214, 40],
    height: 0.2, dorsal: fin(-0.24, 0.24, 0.06), ventral: fin(-0.24, 0.1, 0.05), pattern: 'swoosh',
  },
  pufferfish: {
    ...fish, back: [186, 134, 60], side: [240, 204, 110], belly: [255, 250, 230], fin: [230, 160, 70],
    height: 0.29, blunt: 0.45, dorsal: fin(-0.2, -0.05, 0.07), ventral: fin(-0.2, -0.08, 0.05),
    tail: 0.09, fork: 0, pattern: 'spots',
  },
  tetra: {
    ...fish, back: [40, 80, 110], side: [90, 170, 190], belly: [214, 232, 236], fin: [170, 215, 220],
    height: 0.13, pattern: 'neon',
  },
  clownfish: {
    ...fish, back: [226, 84, 16], side: [255, 122, 30], belly: [255, 160, 70], fin: [255, 130, 30],
    height: 0.18, dorsal: fin(-0.22, 0.2, 0.07), tail: 0.13, fork: 0, pattern: 'bands',
  },
  shark: {
    ...fish, back: [84, 104, 124], side: [134, 156, 174], belly: [236, 242, 246], fin: [92, 112, 132],
    height: 0.105, front: 1, dorsal: fin(-0.06, 0.13, 0.13), ventral: fin(0.02, 0.2, 0.09),
    tail: 0.17, fork: 1, pattern: 'gills',
  },
  whale: {
    ...fish, back: [66, 108, 160], side: [104, 150, 200], belly: [228, 238, 246], fin: [58, 98, 150],
    height: 0.165, front: 1.35, blunt: 0.42, dorsal: fin(-0.2, -0.1, 0.035), ventral: fin(0.05, 0.2, 0.05),
    tail: 0.14, fork: 0.8, pattern: 'grooves',
  },
};

export const MEANING = {
  angelfish: 'angelfish: a picture',
  tang: 'tang: film or music',
  pufferfish: 'pufferfish: an archive',
  tetra: 'tetra: code',
  clownfish: 'clownfish: a document',
  goldfish: 'goldfish: another file',
  shark: 'shark: 1 GB or more',
  whale: 'whale: 10 GB or more',
  turtle: 'turtle: a folder',
  skeleton: 'bones: untouched for a year',
  oldTurtle: 'gray turtle: a folder, untouched for a year',
};

/** The animal for a kind of file, as in `Species::of`. */
export function speciesOf(kind, bytes, isOld) {
  if (kind === 'turtle') return isOld ? 'oldTurtle' : 'turtle';
  if (isOld) return 'skeleton';
  if (bytes >= 10 * GIGABYTE) return 'whale';
  return bytes >= GIGABYTE ? 'shark' : kind;
}

/** The length in columns. Ten times the size adds about the same each time. */
export function lengthOf(bytes, isFolder) {
  const digits = floor(Math.log2(max(1, bytes / 1000)));
  return (isFolder ? 7 : 4.5) + digits * 0.3 + (digits / 10) ** 3 * 2.3 + 0.5;
}

const finAt = (f, u) => {
  const place = (u - f.start) / (f.end - f.start);
  return place >= 0 && place < 1 ? f.height * sin(PI * place ** 0.65) : 0;
};

function bodyAt(look, u) {
  const place = (u + 0.28) / 0.78;
  if (place < 0 || place >= 1) return 0;
  const curve = max(0, sin(PI * place ** look.front));
  return look.height * max(curve ** look.blunt, 0.2 * (1 - place));
}

function skin(look, u, v, height, phase) {
  const base = height < 0 ? mix(look.side, look.back, -height * 1.3) : mix(look.side, look.belly, height * 1.4);
  const dark = [26, 24, 34];
  let color = base;
  switch (look.pattern) {
    case 'scales': color = lighten(base, 0.1 * sin(u * 70) * sin(v * 80)); break;
    case 'bars': if ([0.3, 0.1, -0.13].some((at) => abs(u - at) < 0.03)) color = dark; break;
    case 'swoosh': if (u < 0.2 && abs(v + 0.03 - 0.09 * cos(u * 9)) < 0.035) color = [12, 18, 70]; break;
    case 'spots': if (sin(u * 34) * sin(v * 40 + u * 11) > 0.45 && height < 0.35) color = darken(base, 0.55); break;
    case 'neon':
      if (height >= -0.5 && height < 0) color = [60, 240, 255];
      else if (height >= 0 && u < 0.08) color = [240, 50, 60];
      break;
    case 'bands': {
      const near = (at) => abs(u - at - 0.02 * cos(height * 2));
      const distance = min(near(0.24), near(-0.01), near(-0.23));
      if (distance < 0.032) color = [250, 250, 250];
      else if (distance < 0.046) color = dark;
      break;
    }
    case 'gills': {
      const isGill = u >= 0.19 && u < 0.27 && sin(u * 110) > 0.55 && abs(height) < 0.6;
      const isSmile = u > 0.33 && height >= 0.45 && height < 0.62;
      if (isGill || isSmile) color = darken(base, 0.55);
      else if (height >= 0.25) color = look.belly;
      break;
    }
    case 'grooves': if (height > 0.3 && u > -0.05 && sin(v * 260) > 0.3) color = darken(base, 0.25); break;
  }
  if (abs(u - 0.22 + height * height * 0.05) < 0.013 || (u > 0.44 && height >= 0.1 && height < 0.45)) {
    color = darken(color, 0.3);
  }
  // A fin on the side, which rows slowly.
  const down = v - look.height * 0.35;
  const along = u - 0.08 + down * (0.8 + 0.5 * sin(phase));
  if ((along / 0.075) ** 2 + (down / (look.height * 0.32)) ** 2 < 1) color = darken(look.fin, 0.12);
  if (height < -0.55) return lighten(color, 0.16);
  return height >= 0.8 ? darken(color, 0.22) : color;
}

function fishAt(look, u, v, phase) {
  const body = bodyAt(look, u);
  if (abs(v) < body) return skin(look, u, v, v / body, phase);
  const height = finAt(v < 0 ? look.dorsal : look.ventral, u);
  if (body > 0 && height > 0 && abs(v) < body + height) {
    return darken(look.fin, 0.12 + 0.12 * sin(u * 90 + v * 30));
  }
  const place = (-0.24 - u) / (0.22 + 0.04 * sin(phase));
  const wide = 0.03 + look.tail * place;
  const cut = look.fork * look.tail * max(0, place - 0.4) * 1.5;
  if (place >= 0 && place < 1 && abs(v) < wide && abs(v) >= cut) {
    return darken(mix(look.side, look.fin, place * 3), 0.15 + 0.15 * sin(v * 110));
  }
  return null;
}

function eye(u, v, x, y, length) {
  const distance = hypot(u - x, (v - y) * 0.8) * length;
  const size = max(0.45, length * 0.03);
  if (distance < size * 0.62) return PUPIL;
  return distance < size && length > 9 ? EYE : null;
}

const inOval = (u, v, x, y, a, b) => ((u - x) / a) ** 2 + ((v - y) / b) ** 2 < 1;

function inFlipper(u, v, x, y, a, b, angle) {
  const [s, c] = [sin(angle), cos(angle)];
  const along = (v - y) * s - (u - x) * c;
  const across = (u - x) * s + (v - y) * c;
  return inOval(along, across, a, 0, a, b);
}

function turtleAt(u, v, phase, length, isOld) {
  const [body, shell, line, rim] = isOld
    ? [[132, 140, 128], [150, 158, 146], [96, 110, 92], [190, 192, 178]]
    : [[110, 178, 96], [142, 104, 48], [82, 56, 26], [224, 190, 110]];
  const beat = sin(phase);
  const look = eye(u, v, 0.4, -0.055, length);
  if (look) return look;
  if (
    inFlipper(u, v, 0.17, 0.05, 0.13, 0.035, 0.95 + 0.55 * beat) ||
    inFlipper(u, v, -0.26, 0.05, 0.08, 0.03, 0.5 - 0.35 * beat)
  ) {
    return darken(body, sin(u * 80) * sin(v * 95) > 0.35 ? 0.3 : 0.05);
  }
  if (inOval(u, v, -0.05, 0.05, 0.32, v < 0.05 ? 0.27 : 0.05)) {
    if (v > 0.035) return rim;
    const row = floor((v + 0.3) * 11);
    const isLine = wrap(u * 8 + row * 0.5, 1) < 0.16 || wrap((v + 0.3) * 11, 1) < 0.2;
    return isLine ? line : lighten(shell, max(0, -v * 1.5));
  }
  if (inOval(u, v, 0.27, 0, 0.12, 0.045) || inOval(u, v, 0.39, -0.03, 0.095, 0.075)) {
    return v > 0 ? lighten(body, 0.25) : body;
  }
  return inOval(u, v, -0.4, 0.06, 0.06, 0.02) ? body : null;
}

function skeletonAt(u, v, length) {
  if (inOval(u, v, 0.36, -0.02, 0.045, 0.05)) return PUPIL;
  const isMouth = u > 0.4 && v >= 0.025 && v < 0.055;
  if (inOval(u, v, 0.34, 0, 0.16, 0.13) && !isMouth) return lighten(BONE, max(0, -v * 2));
  const thin = max(0.016, 0.55 / length);
  const isSpine = u >= -0.3 && u < 0.2 && abs(v) < thin;
  const step = wrap(u + abs(v) * 0.35 + 0.3, 0.078);
  const isRib = u >= -0.24 && u < 0.19 && step < max(thin, 0.028) && abs(v) < 0.19 * sin((PI * (u + 0.3)) / 0.52);
  const open = (-0.28 - u) * 0.75;
  const isTail = u >= -0.48 && u < -0.28 && (abs(abs(v) - open) < thin * 1.2 || (abs(v) < thin && u > -0.4));
  return isSpine || isRib || isTail ? darken(BONE, max(0, v * 1.5)) : null;
}

/** Half of the height, as a share of the length. */
export function halfHeight(species) {
  if (species === 'turtle' || species === 'oldTurtle') return 0.3;
  if (species === 'skeleton') return 0.2;
  const look = LOOKS[species];
  return look.height + max(look.dorsal.height, look.ventral.height);
}

/** Draws an animal. `pose` has x and y in columns and rows of the picture. */
export function drawAnimal(picture, species, pose, tint = (color) => color) {
  const { x, y, length, facing = 1, phase = 0, girth = 1 } = pose;
  const look = LOOKS[species];
  const wide = max(0.3, abs(facing)) * (facing < 0 ? -1 : 1);
  const high = (length * girth * halfHeight(species)) / 2 + length * 0.02 + 0.5;
  picture.draw(x - length * 0.52 - 1, x + length * 0.52 + 1, y - high, y + high, (column, row) => {
    const u = (column - x) / (length * wide);
    let v = ((row - y) * 2) / (length * girth);
    v += 0.03 * sin(phase + u * 6) * (0.5 - u);
    let color;
    if (species === 'skeleton') color = skeletonAt(u, v, length);
    else if (!look) color = turtleAt(u, v, phase, length, species === 'oldTurtle');
    else color = eye(u, v, 0.36, -look.height * 0.3, length) ?? fishAt(look, u, v, phase);
    return color && tint(color);
  });
}

/* A picture of cells, which the browser shows larger */

export class Picture {
  constructor(canvas) {
    this.canvas = canvas;
    this.context = canvas.getContext('2d');
  }

  resize(width, height, cell) {
    this.width = max(1, Math.ceil(width / cell));
    this.height = max(1, Math.ceil(height / cell));
    if (this.canvas.width !== this.width || this.canvas.height !== this.height) {
      this.canvas.width = this.width;
      this.canvas.height = this.height;
      this.image = this.context.createImageData(this.width, this.height);
      this.image.data.fill(255);
    }
    this.canvas.style.width = `${this.width * cell}px`;
    this.canvas.style.height = `${this.height * cell}px`;
    this.columns = this.width / 2;
    this.rows = this.height / 4;
    /** The row of the world at the top of the picture. */
    this.top = 0;
  }

  /** Calls `paint` for each cell of an area, in columns and rows. */
  draw(left, right, above, below, paint) {
    const [x0, x1] = [max(0, floor(left * 2)), min(this.width, Math.ceil(right * 2))];
    const y0 = max(0, floor((above - this.top) * 4));
    const y1 = min(this.height, Math.ceil((below - this.top) * 4));
    const { data } = this.image;
    for (let y = y0; y < y1; y += 1) {
      for (let x = x0; x < x1; x += 1) {
        const color = paint((x + 0.5) / 2, (y + 0.5) / 4 + this.top);
        if (color) {
          const at = (y * this.width + x) * 4;
          data[at] = color[0];
          data[at + 1] = color[1];
          data[at + 2] = color[2];
        }
      }
    }
  }

  /** Fills everything with blocks of two by two cells, as large as in the app. */
  fill(paint) {
    const { data } = this.image;
    const shift = floor(this.top * 4) % 2;
    for (let y = -shift; y < this.height; y += 2) {
      for (let x = 0; x < this.width; x += 2) {
        const color = paint((x + 1) / 2, (y + 1) / 4 + this.top);
        for (let down = max(0, y); down < min(this.height, y + 2); down += 1) {
          for (let across = x; across < min(this.width, x + 2); across += 1) {
            const at = (down * this.width + across) * 4;
            data[at] = color[0];
            data[at + 1] = color[1];
            data[at + 2] = color[2];
          }
        }
      }
    }
  }

  show() {
    this.context.putImageData(this.image, 0, 0);
  }
}

/* Scenery */

const WATER = [[74, 190, 214], [22, 118, 178], [10, 62, 124], [5, 28, 70]];
const MUD = [[158, 160, 98], [36, 38, 18]];

export function water(depth, murk = 0) {
  const [top, upper, lower, bottom] = WATER;
  let color;
  if (depth < 0.3) color = mix(top, upper, depth / 0.3);
  else if (depth < 0.65) color = mix(upper, lower, (depth - 0.3) / 0.35);
  else color = mix(lower, bottom, (depth - 0.65) / 0.35);
  return murk > 0 ? mix(color, mud(depth), 0.7 * murk) : color;
}

const mud = (depth) => mix(MUD[0], MUD[1], Math.sqrt(clamp(depth, 0, 1)));

/** Mud in front of the scenery. */
export function cloud(picture, { ground, murk }) {
  if (murk <= 0) return;
  const { data } = picture.image;
  const thick = 0.7 * murk;
  for (let y = 0; y < picture.height; y += 1) {
    const color = mud(((y + 0.5) / 4 + picture.top - 1) / (ground - 1));
    for (let at = y * picture.width * 4, end = at + picture.width * 4; at < end; at += 4) {
      for (let part = 0; part < 3; part += 1) data[at + part] += (color[part] - data[at + part]) * thick;
    }
  }
}

/** Water, hills far away and rays of light. `ground` is the row of the sand. */
export function paintWater(picture, { ground, time, hills = 0 }) {
  picture.fill((x, y) => {
    const wave = 0.55 + 0.25 * sin(x * 0.21 + time * 1.3) + 0.15 * sin(x * 0.47 - time * 0.9);
    if (y < wave) return [206, 236, 244];
    const depth = clamp((y - 1) / (ground - 1), 0, 1);
    let color = water(depth);
    if (hills) {
      const place = 1 - (ground - y) / hills;
      const far = 0.7 - 0.09 * sin(x * 0.045 + 0.6) - 0.05 * sin(x * 0.11);
      const near = 0.86 - 0.08 * sin(x * 0.06 + 3.4) - 0.035 * sin(x * 0.19 + 1);
      if (place > near) color = mix(color, [4, 24, 52], 0.75);
      else if (place > far) color = mix(color, [6, 40, 84], 0.5);
    }
    const across = x + y * 0.9;
    const ray = sin(across * 0.13 + time * 0.11) + sin(across * 0.057 - time * 0.07) + 0.5 * sin(across * 0.31 + time * 0.17);
    color = mix(color, [190, 244, 236], max(0, ray - 0.4) * 0.17 * (1 - depth) ** 1.4);
    return y < wave + 1.3 ? mix(color, [226, 252, 250], (1 - (y - wave) / 1.3) * 0.75) : color;
  });
}

function drawLine(picture, x0, y0, x1, y1, radius, color) {
  const [along, down] = [x1 - x0, (y1 - y0) * 2];
  const square = max(0.01, along * along + down * down);
  picture.draw(min(x0, x1) - radius, max(x0, x1) + radius, min(y0, y1) - radius, max(y0, y1) + radius, (x, y) => {
    const [a, b] = [x - x0, (y - y0) * 2];
    const place = clamp((a * along + b * down) / square, 0, 1);
    const left = a - along * place;
    return hypot(left, b - down * place) < radius ? darken(color, 0.12 + (0.3 * left) / radius) : null;
  });
}

function branch(picture, x, y, angle, long, count, color) {
  const [x1, y1] = [x + cos(angle) * long, y + (sin(angle) * long) / 2];
  drawLine(picture, x, y, x1, y1, 0.3 + 0.13 * count, darken(color, 0.09 * count));
  if (count > 0) {
    const turn = 0.42 + 0.05 * count;
    branch(picture, x1, y1, angle - turn, long * 0.84, count - 1, color);
    branch(picture, x1, y1, angle + turn * 0.8, long * 0.76, count - 1, color);
  }
}

function rock(picture, x, wide, high, ground) {
  picture.draw(x - wide, x + wide, ground - high, ground, (column, row) => {
    const [across, up] = [(column - x) / wide, (ground - row) / high];
    const distance = hypot(across, up) + 0.09 * sin(across * 9 + x) + 0.05 * sin(across * 23);
    if (distance > 0.92) return null;
    const grain = share(floor(column * 2) * 57 + floor(row * 4) * 131);
    const stone = mix([34, 44, 62], [126, 136, 142], up * 0.5 - across * 0.35 + grain * 0.16);
    return distance > 0.72 && up > 0.35 && grain > 0.3 ? mix(stone, [70, 142, 86], 0.6) : stone;
  });
}

function brainCoral(picture, x, ground) {
  picture.draw(x - 5, x + 5, ground - 2.4, ground, (column, row) => {
    const [across, up] = [(column - x) / 5, (ground - row) / 2.4];
    if (hypot(across, up) > 1) return null;
    const color = mix([128, 82, 40], [232, 184, 92], up * 0.8 - across * 0.3 + 0.2);
    return sin(across * 13 + sin(up * 9) * 1.8) > 0.25 ? darken(color, 0.35) : color;
  });
}

function kelp(picture, x, high, seed, ground, time) {
  const root = ground + 0.8;
  const start = share(seed) * 2 * PI;
  picture.draw(x - 7, x + 7, root - high, root, (column, row) => {
    const up = root - row;
    const across = column - x - (up / high) ** 1.4 * 3 * sin(time * 0.55 + start - up * 0.16);
    const place = up / 1.7 + (across < 0 ? 0.5 : 0) - abs(across) * 0.22;
    const leaf = sin(wrap(place, 1) * PI) ** 0.7 * 2.1 * (1.1 - (up / high) * 0.6);
    const green = mix([10, 66, 58], [112, 172, 62], up / high);
    if (abs(across) < 0.3) return darken(green, 0.3);
    return abs(across) < leaf ? lighten(green, 0.12 - 0.05 * across) : null;
  });
}

function anemone(picture, x, ground, time) {
  for (const arm of [-4, 4, -3, 3, -2, 2, -1, 1, 0]) {
    const sway = 0.5 * sin(time * 1.1 + arm * 0.7 + x);
    const [mx, my] = [x + arm * 0.5, ground - 1];
    const [tx, ty] = [x + arm * 0.85 + sway, ground - 2.5 + abs(arm) * 0.22];
    drawLine(picture, x + arm * 0.3, ground, mx, my, 0.42, darken([226, 92, 168], 0.3));
    drawLine(picture, mx, my, tx, ty, 0.4, [226, 92, 168]);
    drawLine(picture, tx, ty, tx, ty, 0.45, [255, 226, 160]);
  }
}

/** The floor with everything that grows on it. */
export function paintFloor(picture, { ground, time }) {
  const w = picture.columns;
  const base = ground + 0.6;
  for (const [at, wide, high] of [[0.17, 9, 3.2], [0.7, 12, 4.2], [0.78, 7, 2.4]]) rock(picture, at * w, wide, high, base);
  for (const [at, long, color] of [[0.235, 2.6, [255, 104, 132]], [0.655, 3.4, [255, 150, 64]], [0.83, 2.4, [255, 104, 132]]]) {
    branch(picture, at * w, base, -PI / 2, long, 4, color);
  }
  picture.draw(0, w, ground - 1, ground + 40, (x, y) => {
    const down = y - ground - 0.45 * sin(x * 0.08) - 0.25 * sin(x * 0.21 + 1);
    if (down < 0) return null;
    const ripple = sin(x * 0.5 + y * 2.6 + sin(x * 0.13) * 3);
    const light = sin(x * 0.33 + time * 0.5) * sin(x * 0.19 - y * 1.7 - time * 0.4);
    const color = lighten(mix([204, 182, 132], [122, 106, 92], down / 4.5), 0.05 * ripple + 0.16 * max(0, light));
    return down < 0.5 ? lighten(color, 0.16) : color;
  });
  brainCoral(picture, 0.52 * w, ground + 0.7);
  const plants = [[0.03, 27], [0.075, 19], [0.11, 31], [0.9, 22], [0.94, 33], [0.975, 18]];
  plants.forEach(([at, high], index) => kelp(picture, at * w, high, index + 1, ground, time));
  for (const at of [0.3, 0.6, 0.87]) anemone(picture, at * w, ground + 0.9, time);
}

/** Bubbles that rise from a few places and get larger. */
export function paintBubbles(picture, { ground, time }) {
  for (let index = 0; index < 26; index += 1) {
    const start = share(index + 3);
    const place = wrap(time * (0.012 + 0.008 * start) + start * 7, 1);
    const y = ground - place * (ground - 1);
    if (y < picture.top - 1 || y > picture.top + picture.rows + 1) continue;
    // On the corner of a cell, so that every bubble is round.
    const x = Math.round(([0.2, 0.43, 0.68, 0.81][index % 4] * picture.columns + start * 3 + sin(y * 0.7 + start * 6.28) * 0.9) * 2) / 2;
    const middle = Math.round((y - picture.top) * 4) / 4 + picture.top;
    const radius = place < 0.25 ? 0.5 : place < 0.6 ? 1 : 1.5;
    picture.draw(x - radius, x + radius, middle - radius / 2, middle + radius / 2, (a, b) => {
      const distance = hypot(a - x, (b - middle) * 2);
      return distance < radius + 0.1 && distance > radius - 0.55 ? [206, 240, 250] : null;
    });
  }
}
