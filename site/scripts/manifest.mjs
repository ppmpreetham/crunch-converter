import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";

const json = execFileSync("cargo", ["run", "--quiet", "--release", "-p", "crunch-manifest"], {
  cwd: "..",
  encoding: "utf8",
  maxBuffer: 1 << 26,
});
mkdirSync("src/data", { recursive: true });
writeFileSync("src/data/manifest.json", json);
