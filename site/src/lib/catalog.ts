import manifest from "../data/manifest.json";

export interface FormatInfo {
  extension: string;
  category: string;
  aliases: string[];
}

export type Engine = string;

const routes: Record<string, Record<string, Engine[]>> = manifest.routes;

export const categories: string[] = manifest.categories;
export const formats: FormatInfo[] = manifest.formats;
export const ffmpegArguments: Record<string, string[]> = manifest.ffmpeg;

const names = new Map(
  formats.flatMap((format) => [format.extension, ...format.aliases].map((name) => [name, format.extension] as const)),
);
const byExtension = new Map(formats.map((format) => [format.extension, format]));

export const FFMPEG = "ffmpeg";

export function detect(fileName: string): string | undefined {
  const parts = fileName.toLowerCase().split(".");
  return [2, 1]
    .filter((count) => parts.length > count)
    .map((count) => names.get(parts.slice(-count).join(".")))
    .find((extension) => extension !== undefined);
}

export function format(extension: string): FormatInfo | undefined {
  return byExtension.get(extension);
}

export function inCategory(category: string): FormatInfo[] {
  return formats.filter((format) => format.category === category);
}

export function edges(from: string): [string, Engine[]][] {
  return Object.entries(routes[from] ?? {});
}

export function readable(extension: string): boolean {
  return edges(extension).length > 0;
}

export function title(category: string): string {
  return category === "cad" ? "CAD" : category.charAt(0).toUpperCase() + category.slice(1);
}

export function label(extension: string): string {
  return extension.toUpperCase();
}

export const spellings = (format: FormatInfo): string[] => [format.extension, ...format.aliases];

export const formatCount = formats.filter((format) => readable(format.extension)).flatMap(spellings).length;
