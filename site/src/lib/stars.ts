import { repository } from "./site";

const compact = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });
const endpoint = repository.replace("https://github.com/", "https://api.github.com/repos/");

async function count(): Promise<string | undefined> {
  try {
    const response = await fetch(endpoint, { headers: { Accept: "application/vnd.github+json" }, signal: AbortSignal.timeout(4000) });
    if (!response.ok) return undefined;
    const { stargazers_count: stars } = (await response.json()) as { stargazers_count?: number };
    return typeof stars === "number" ? compact.format(stars) : undefined;
  } catch {
    return undefined;
  }
}

export const stars = count();
