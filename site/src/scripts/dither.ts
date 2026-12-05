const CELL = 3;
const FRAME_GAP = 33;
const IDLE_GAP = 66;
const PERIOD = 14;
const REVEAL = 1400;
const DENSITY = 0.62;
const ORIGIN_X = 0.88;
const ORIGIN_Y = -0.15;
const REACH = 1.05;
const SPOT_RADIUS = 0.17;
const SPOT_REACH = 1.8;
const BEND_FLOOR = 0.06;
const SPOT_GAIN = 0.42;
const SPOT_BEND = 1.6;
const FOLLOW = 0.16;
const SETTLE = 0.002;
const AMBIENT_SCROLL = 0.7;
const TAU = Math.PI * 2;

const BAYER = (() => {
  const grow = (matrix: number[][]): number[][] => {
    const size = matrix.length;
    const quadrant = [0, 2, 3, 1];
    return Array.from({ length: size * 2 }, (_, y) =>
      Array.from({ length: size * 2 }, (_, x) => 4 * matrix[y % size]![x % size]! + quadrant[Number(y >= size) * 2 + Number(x >= size)]!),
    );
  };
  const eight = grow(grow(grow([[0]])));
  return Float32Array.from(eight.flat(), (value) => (value + 0.5) / 64);
})();

interface Grid {
  width: number;
  height: number;
  image: ImageData;
  pixels: Uint32Array;
  falloff: Float32Array;
  waveSin: Float32Array;
  waveCos: Float32Array;
  bandSin: Float32Array;
  bandCos: Float32Array;
  blank: boolean;
}

interface Pointer {
  u: number;
  v: number;
  strength: number;
}

interface Target {
  x: number;
  y: number;
  active: boolean;
}

interface Row {
  waveShift: number;
  waveSin: number;
  waveCos: number;
  waveScale: number;
  bandSin: number;
  bandCos: number;
}

const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const finePointer = matchMedia("(hover: hover) and (pointer: fine)");
const clamp = (value: number): number => Math.min(1, Math.max(0, value));
const easeOut = (value: number): number => 1 - (1 - value) ** 3;
const table = (length: number, value: (index: number) => number): Float32Array => Float32Array.from({ length }, (_, index) => value(index));

function ink(canvas: HTMLCanvasElement): number {
  const [red = 0, green = 0, blue = 0, alpha = 1] = (getComputedStyle(canvas).color.match(/[\d.]+/g) ?? []).map(Number);
  return ((Math.round(alpha * 255) << 24) | (blue << 16) | (green << 8) | red) >>> 0;
}

function row(v: number, phase: number): Row {
  const waveShift = phase + Math.sin(v * 5 - phase * 0.7) * 1.3;
  const band = TAU * 0.35 * v - phase;
  return {
    waveShift,
    waveSin: Math.sin(waveShift),
    waveCos: Math.cos(waveShift),
    waveScale: Math.cos(v * 6 - phase * 0.5),
    bandSin: Math.sin(band),
    bandCos: Math.cos(band),
  };
}

function bentWaves(u: number, v: number, bent: number): number {
  return 0.5 + 0.5 * Math.sin(u * 7 + bent + Math.sin(v * 5 - bent * 0.7) * 1.3) * Math.cos(v * 6 - bent * 0.5);
}

function lift(x: number, y: number, grid: Grid, pointer: Pointer): number {
  const distance = Math.hypot((x / grid.width - pointer.u) * (grid.width / grid.height), y / grid.height - pointer.v) / SPOT_RADIUS;
  return Math.exp(-distance * distance) * pointer.strength;
}

function spotBox(grid: Grid, pointer: Pointer): [number, number, number, number] {
  if (pointer.strength < SETTLE) return [0, -1, 0, -1];
  const reachY = SPOT_RADIUS * SPOT_REACH * grid.height;
  const centerX = pointer.u * grid.width;
  const centerY = pointer.v * grid.height;
  const clampX = (value: number) => Math.min(grid.width - 1, Math.max(0, Math.round(value)));
  const clampY = (value: number) => Math.min(grid.height - 1, Math.max(0, Math.round(value)));
  return [clampX(centerX - reachY), clampX(centerX + reachY), clampY(centerY - reachY), clampY(centerY + reachY)];
}

function paint(context: CanvasRenderingContext2D, grid: Grid, phase: number, progress: number, pointer: Pointer): void {
  const ambient = clamp(1 - scrollY / (innerHeight * AMBIENT_SCROLL));
  if (ambient === 0 && pointer.strength < SETTLE) {
    if (!grid.blank) {
      grid.pixels.fill(0);
      context.putImageData(grid.image, 0, 0);
      grid.blank = true;
    }
    return;
  }
  grid.blank = false;
  const color = ink(context.canvas);
  const [left, right, top, bottom] = spotBox(grid, pointer);
  for (let y = 0; y < grid.height; y += 1) {
    const v = y / grid.height;
    const terms = row(v, phase);
    const develop = (progress >= 1 ? 1 : easeOut(clamp(progress * 1.5 - v * 0.5))) * DENSITY * ambient;
    const inSpotRow = y >= top && y <= bottom;
    const base = y * grid.width;
    const threshold = (y & 7) * 8;
    for (let x = 0; x < grid.width; x += 1) {
      const falloff = grid.falloff[base + x]! * develop;
      const raised = inSpotRow && x >= left && x <= right ? lift(x, y, grid, pointer) : 0;
      if (falloff === 0 && raised < SETTLE) {
        grid.pixels[base + x] = 0;
        continue;
      }
      const waves =
        raised < BEND_FLOOR
          ? 0.5 + 0.5 * (grid.waveSin[x]! * terms.waveCos + grid.waveCos[x]! * terms.waveSin) * terms.waveScale
          : bentWaves(x / grid.width, v, phase + raised * SPOT_BEND);
      const band = (0.5 + 0.5 * (grid.bandCos[x]! * terms.bandCos - grid.bandSin[x]! * terms.bandSin)) ** 6;
      const value = falloff * (0.4 + 0.6 * waves) * (1 + 0.5 * band) + raised * SPOT_GAIN * (0.5 + 0.5 * waves);
      grid.pixels[base + x] = value > BAYER[threshold + (x & 7)]! ? color : 0;
    }
  }
  context.putImageData(grid.image, 0, 0);
}

function measure(canvas: HTMLCanvasElement, context: CanvasRenderingContext2D): Grid {
  const box = canvas.getBoundingClientRect();
  const width = Math.max(1, Math.ceil(box.width / CELL));
  const height = Math.max(1, Math.ceil(box.height / CELL));
  canvas.width = width;
  canvas.height = height;
  const image = context.createImageData(width, height);
  const falloff = table(width * height, (index) => {
    const distance = Math.hypot(((index % width) / width - ORIGIN_X) * 1.6, Math.floor(index / width) / height - ORIGIN_Y) / REACH;
    return clamp(1 - distance) ** 1.5;
  });
  return {
    width,
    height,
    image,
    pixels: new Uint32Array(image.data.buffer),
    falloff,
    waveSin: table(width, (x) => Math.sin((x / width) * 7)),
    waveCos: table(width, (x) => Math.cos((x / width) * 7)),
    bandSin: table(width, (x) => Math.sin(TAU * 0.9 * (x / width))),
    bandCos: table(width, (x) => Math.cos(TAU * 0.9 * (x / width))),
    blank: false,
  };
}

function follow(pointer: Pointer, target: Target): Pointer {
  const u = target.x / innerWidth;
  const v = target.y / innerHeight;
  const strength = pointer.strength + ((target.active ? 1 : 0) - pointer.strength) * FOLLOW;
  const jump = pointer.strength < SETTLE;
  return { u: jump ? u : pointer.u + (u - pointer.u) * FOLLOW, v: jump ? v : pointer.v + (v - pointer.v) * FOLLOW, strength };
}

function track(target: Target): void {
  window.addEventListener(
    "pointermove",
    (event) => {
      target.x = event.clientX;
      target.y = event.clientY;
      target.active = event.pointerType === "mouse" && finePointer.matches && !reduced.matches;
    },
    { passive: true },
  );
  document.documentElement.addEventListener("pointerleave", () => {
    target.active = false;
  });
  window.addEventListener("blur", () => {
    target.active = false;
  });
}

export function mountDither(canvas: HTMLCanvasElement): void {
  const context = canvas.getContext("2d");
  if (!context) return;
  let grid = measure(canvas, context);
  let frame = 0;
  let last = 0;
  let pointer: Pointer = { u: 0.5, v: 0.5, strength: 0 };
  const target: Target = { x: 0, y: 0, active: false };
  const start = performance.now();
  const phase = (now: number): number => (reduced.matches ? 0 : ((now - start) / 1000 / PERIOD) * TAU);
  const progress = (now: number): number => (reduced.matches ? 1 : (now - start) / REVEAL);
  const draw = () => {
    grid.blank = false;
    paint(context, grid, phase(performance.now()), progress(performance.now()), pointer);
  };
  const tick = (now: number) => {
    frame = 0;
    if (document.hidden || reduced.matches) return;
    if (now - last >= (pointer.strength > SETTLE || target.active ? FRAME_GAP : IDLE_GAP)) {
      last = now;
      pointer = follow(pointer, target);
      paint(context, grid, phase(now), progress(now), pointer);
    }
    frame = requestAnimationFrame(tick);
  };
  const resume = () => {
    if (reduced.matches) {
      draw();
      return;
    }
    frame ||= requestAnimationFrame(tick);
  };
  new ResizeObserver(() => {
    grid = measure(canvas, context);
    draw();
  }).observe(canvas);
  new MutationObserver(draw).observe(document.head, { subtree: true, attributes: true, attributeFilter: ["content"] });
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", draw);
  reduced.addEventListener("change", resume);
  document.addEventListener("visibilitychange", resume);
  window.addEventListener(
    "scroll",
    () => {
      if (reduced.matches) requestAnimationFrame(draw);
    },
    { passive: true },
  );
  track(target);
  resume();
}
