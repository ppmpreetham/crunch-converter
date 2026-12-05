import type { APIRoute } from "astro";
import { base } from "../lib/paths";

const agents = ["OAI-SearchBot", "ChatGPT-User", "GPTBot", "Claude-SearchBot", "Claude-User", "ClaudeBot", "PerplexityBot", "Perplexity-User", "Google-Extended", "Applebot-Extended"];
const signal = "Content-Signal: search=yes, ai-input=yes, ai-train=yes";

export const GET: APIRoute = ({ site }) =>
  new Response(
    [
      ...agents.map((agent) => `User-agent: ${agent}`),
      "Allow: /",
      signal,
      "",
      "User-agent: *",
      "Allow: /",
      signal,
      "",
      `Sitemap: ${new URL(`${base}sitemap-index.xml`, site)}`,
      "",
    ].join("\n"),
    { headers: { "Content-Type": "text/plain; charset=utf-8" } },
  );
