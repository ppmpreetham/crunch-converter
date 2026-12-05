import { execFileSync } from "node:child_process";

const domains = ["document", "sheet", "image", "vector", "archive", "font", "audio"];

for (const domain of domains) {
  execFileSync(
    "wasm-pack",
    [
      "build", "crates/wasm",
      "--target", "web",
      "--out-dir", `../../site/public/wasm/${domain}`,
      "--out-name", "engine",
      "--release", "--no-pack",
      "--", "--no-default-features", "--features", domain,
    ],
    { cwd: "..", stdio: "inherit" },
  );
}
