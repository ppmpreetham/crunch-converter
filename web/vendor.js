import { cpSync, rmSync } from "node:fs";

const packages = {
  ffmpeg: "node_modules/@ffmpeg/ffmpeg/dist/esm",
  util: "node_modules/@ffmpeg/util/dist/esm",
  core: "node_modules/@ffmpeg/core/dist/esm",
};

rmSync("vendor", { recursive: true, force: true });
for (const [name, source] of Object.entries(packages)) {
  cpSync(source, `vendor/${name}`, { recursive: true });
}
