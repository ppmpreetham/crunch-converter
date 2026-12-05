import type { APIRoute } from "astro";
import { base } from "../lib/paths";
import { name, shortName, summary, themeDark, themeLight } from "../lib/site";

const icon = (file: string, size: number, purpose: string) => ({ src: `${base}${file}`, sizes: `${size}x${size}`, type: "image/png", purpose });

export const GET: APIRoute = () =>
  Response.json({
    name,
    short_name: shortName,
    description: summary,
    id: base,
    start_url: base,
    scope: base,
    display: "standalone",
    background_color: themeDark,
    theme_color: themeLight,
    categories: ["productivity", "utilities"],
    icons: [icon("icon-192.png", 192, "any"), icon("icon-512.png", 512, "any"), icon("icon-maskable.png", 512, "maskable")],
  });
