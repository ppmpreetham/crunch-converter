import { cpSync, readFileSync, rmSync, writeFileSync } from "node:fs";

const PART_BYTES = 20 * 1024 * 1024;
const target = "public/vendor/ffmpeg-core";
const wasm = `${target}/ffmpeg-core.wasm`;

rmSync("public/vendor", { recursive: true, force: true });
cpSync("node_modules/@ffmpeg/core/dist/esm", target, { recursive: true });
const bytes = readFileSync(wasm);
Array.from({ length: Math.ceil(bytes.byteLength / PART_BYTES) }, (_, index) => index).forEach((index) =>
  writeFileSync(`${wasm}.part${index}`, bytes.subarray(index * PART_BYTES, (index + 1) * PART_BYTES)),
);
rmSync(wasm);
