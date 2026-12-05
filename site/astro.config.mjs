import { defineConfig } from "astro/config";
import sitemap from "@astrojs/sitemap";

export default defineConfig({
  site: process.env.SITE_URL ?? "https://ppmpreetham.github.io",
  base: process.env.BASE_PATH ?? "/",
  trailingSlash: "never",
  build: { format: "file" },
  integrations: [sitemap()],
  vite: {
    worker: { format: "es" },
  },
});
