export const categoryIcons: Record<string, string> = {
  document: "file-text",
  image: "image",
  video: "film-strip",
  audio: "music-notes",
  spreadsheet: "table",
  presentation: "presentation-chart",
  ebook: "book-open",
  archive: "file-zip",
  vector: "bezier-curve",
  cad: "compass-tool",
  font: "text-aa",
};

export const fallbackIcon = "file";

export const iconFor = (category: string): string => categoryIcons[category] ?? fallbackIcon;

export const logoIcon = "arrows-in";
