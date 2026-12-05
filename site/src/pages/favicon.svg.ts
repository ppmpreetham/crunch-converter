import type { APIRoute } from "astro";
import { logo } from "../lib/phosphor";

export const GET: APIRoute = () => new Response(logo(), { headers: { "Content-Type": "image/svg+xml" } });
