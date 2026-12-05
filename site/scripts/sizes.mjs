import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";

const domains = existsSync("public/wasm") ? readdirSync("public/wasm") : [];
const engines = Object.fromEntries(domains.map((domain) => [domain, statSync(`public/wasm/${domain}/engine_bg.wasm`).size]));
const owned = [
  ...domains.flatMap((domain) => [`wasm/${domain}/engine.js`, `wasm/${domain}/engine_bg.wasm`].map((path) => ({ path, engine: domain }))),
  ...["vendor/ffmpeg-core/ffmpeg-core.js", "vendor/ffmpeg-core/ffmpeg-core.wasm"].map((path) => ({ path, engine: "ffmpeg" })),
].filter(({ path }) => existsSync(`public/${path}`));
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex").slice(0, 12);
const files = owned.map(({ path, engine }) => {
  const bytes = readFileSync(`public/${path}`);
  return { path, engine, size: bytes.byteLength, hash: digest(bytes) };
});
const version = digest(files.map((file) => file.hash).join(""));

writeFileSync("src/data/engines.json", JSON.stringify(engines));
writeFileSync("src/data/offline.json", JSON.stringify({ version, files }));
