import { readFileSync } from "node:fs";
import { join } from "node:path";
import { logoIcon } from "./icons";

export type Weight = "regular" | "bold" | "fill";

const ROOT = "node_modules/@phosphor-icons/core/assets";
const TILE = "#fcd535";
const INK = "#1a1500";
const GLYPH_INSET = 40;
const GLYPH_SCALE = 0.6875;

export function phosphor(name: string, weight: Weight = "regular"): string {
  const file = weight === "regular" ? `${name}.svg` : `${name}-${weight}.svg`;
  return readFileSync(join(process.cwd(), ROOT, weight, file), "utf8");
}

const inner = (svg: string): string => svg.replace(/^<svg[^>]*>/, "").replace(/<\/svg>\s*$/, "");

export function logo(radius = 64): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256"><rect width="256" height="256" rx="${radius}" fill="${TILE}"/><g transform="translate(${GLYPH_INSET} ${GLYPH_INSET}) scale(${GLYPH_SCALE})" fill="${INK}">${inner(phosphor(logoIcon, "bold"))}</g></svg>`;
}
