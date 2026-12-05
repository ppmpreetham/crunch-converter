import { cpSync, rmSync } from "node:fs";

rmSync("public/vendor", { recursive: true, force: true });
cpSync("node_modules/@ffmpeg/core/dist/esm", "public/vendor/ffmpeg-core", { recursive: true });
