import { edges, label } from "./catalog";
import { facts, type FormatFacts } from "./formats-info";

export interface Pair {
  from: string;
  to: string;
  slug: string;
}

const curated: [string, string][] = [
  ["webp", "png"], ["webp", "jpg"], ["png", "jpg"], ["jpg", "png"], ["heic", "jpg"], ["heic", "png"], ["png", "webp"],
  ["jpg", "webp"], ["avif", "jpg"], ["png", "ico"], ["jpg", "ico"], ["svg", "png"], ["gif", "png"], ["bmp", "jpg"],
  ["bmp", "png"], ["tiff", "jpg"], ["tiff", "png"], ["jpg", "pdf"], ["png", "pdf"], ["pdf", "jpg"], ["pdf", "png"],
  ["psd", "png"], ["psd", "jpg"], ["cr2", "jpg"], ["nef", "jpg"], ["dng", "jpg"], ["eps", "png"], ["ico", "png"],
  ["png", "avif"], ["mp4", "mp3"], ["mov", "mp4"], ["mkv", "mp4"], ["avi", "mp4"], ["webm", "mp4"], ["mp4", "webm"],
  ["mp4", "gif"], ["mov", "gif"], ["flv", "mp4"], ["wmv", "mp4"], ["mp4", "wav"], ["m4v", "mp4"], ["3gp", "mp4"],
  ["webm", "mp3"], ["wav", "mp3"], ["mp3", "wav"], ["flac", "mp3"], ["m4a", "mp3"], ["aac", "mp3"],
  ["wma", "mp3"], ["aiff", "mp3"], ["opus", "mp3"], ["mp3", "flac"], ["wav", "flac"], ["flac", "wav"], ["m4a", "wav"],
  ["mp3", "m4a"], ["ogg", "mp3"], ["docx", "pdf"], ["pdf", "docx"], ["doc", "pdf"], ["md", "pdf"], ["md", "html"],
  ["html", "pdf"], ["odt", "pdf"], ["txt", "pdf"], ["docx", "txt"], ["pdf", "txt"], ["pages", "pdf"],
  ["odt", "docx"], ["doc", "docx"], ["epub", "pdf"], ["mobi", "epub"], ["azw3", "epub"], ["pdf", "epub"], ["cbr", "pdf"],
  ["cbz", "pdf"], ["xlsx", "csv"], ["csv", "xlsx"], ["xls", "xlsx"], ["xlsx", "pdf"], ["numbers", "xlsx"], ["csv", "json"],
  ["json", "csv"], ["pptx", "pdf"], ["key", "pdf"], ["rar", "zip"], ["7z", "zip"], ["tar.gz", "zip"],
  ["zip", "tar.gz"], ["ttf", "woff2"], ["woff", "ttf"], ["woff2", "ttf"], ["svg", "pdf"], ["ai", "svg"], ["eps", "svg"],
];

const VIDEO = new Set(["mp4", "mov", "mkv", "avi", "webm", "flv", "wmv", "m4v", "3gp", "mpg", "ogg"]);
const RASTER = new Set(["image", "raw photo"]);
const TEXTUAL = new Set(["document", "ebook", "presentation"]);
const IWORK = new Set(["pages", "key", "numbers"]);
const SHEETS = new Set(["spreadsheet", "data"]);

export const engines = (pair: Pair): string[] => edges(pair.from).find(([to]) => to === pair.to)?.[1] ?? [];

export const pairs: Pair[] = curated
  .filter(([from, to]) => facts[from] && facts[to] && edges(from).some(([target]) => target === to))
  .map(([from, to]) => ({ from, to, slug: `${from}-to-${to}` }));

const tips: Record<string, string> = {
  "pptx-to-pdf": "Handy for sharing a deck’s text as a readable handout. For pixel-perfect slides, export to PDF from PowerPoint itself.",
  "cr2-to-jpg": "Shooting RAW+JPEG on a Canon body saves this step next time. Picture Style choices aren’t baked into the raw data, so expect a neutral look.",
  "nef-to-jpg": "Quickest way to share Nikon shots straight off a memory card without opening NX Studio or Lightroom. Picture Control looks set in camera may not carry over.",
  "wmv-to-mp4": "Typical for old Windows Movie Maker exports and camcorder clips that Macs and phones won’t play.",
  "webm-to-mp4": "Common for screen recordings and browser downloads that iPhones, PowerPoint or video editors reject.",
  "avi-to-mp4": "Typical for old camera and DivX-era files. MP4 plays on current phones, TVs and editors.",
  "wma-to-mp3": "Common when moving an old Windows Media Player library to a phone, car stereo or Apple device.",
  "opus-to-mp3": "Common for WhatsApp and Telegram voice notes that need to play in any music player.",
  "odt-to-pdf": "Useful when a LibreOffice document has to go to someone who needs a read-only copy.",
  "pdf-to-txt": "Useful for pulling the words out of a PDF to search, quote or paste into another tool.",
  "pdf-to-docx": "Useful for reusing a PDF’s text in Word. Scanned PDFs without a text layer have no text to pull out.",
  "mobi-to-epub": "Common for reading old Kindle downloads in Apple Books, Kobo or Google Play Books.",
  "azw3-to-epub": "Works for DRM-free Kindle books, such as indie titles or books managed in Calibre, so they open outside Kindle.",
};

export const tipFor = (pair: Pair): string | undefined => tips[pair.slug];

export const pairFor = (from: string, to: string): Pair | undefined => pairs.find((pair) => pair.from === from && pair.to === to);

function imageNotes(from: string, to: string, a: FormatFacts, b: FormatFacts): string[] {
  const A = label(from);
  const B = label(to);
  return [
    a.animation && b.animation === false ? `Animated ${A} files keep only their first frame.` : "",
    a.transparency && to === "jpg" ? "JPG has no transparency, so transparent areas take the colour stored underneath them." : "",
    to === "jpg" ? "Saved at JPG quality 90, a good balance of file size and detail." : "",
    to === "webp" ? "Saved as lossless WebP, so no detail is lost." : "",
    to === "avif" ? "Saved at AVIF quality 80 for a small file." : "",
    to === "ico" ? "Images larger than 256 × 256 are scaled down to fit, the largest standard icon size." : "",
    to === "pdf" && RASTER.has(a.kind) ? `The ${A} becomes a one-page PDF. Transparency is dropped.` : "",
    to === "svg" && RASTER.has(a.kind) ? "The picture is traced into vector shapes, which works best for logos and flat artwork." : "",
    from === "psd" ? "Photoshop layers are merged into the final picture." : "",
    a.kind === "raw photo" ? "The raw sensor data is developed into a finished photo." : "",
    a.kind === "vector image" && RASTER.has(b.kind) ? `The vector artwork is rendered to ${B} pixels.` : "",
    from === "svg" ? "Text inside the SVG isn’t drawn, because no fonts are bundled." : "",
    from === "eps" ? "Only the first page is read." : "",
    (from === "pdf" || from === "ai") && RASTER.has(b.kind) ? "Only the first page is converted." : "",
    from === "ai" && to === "svg" ? "The first artboard is rendered and traced into vector shapes, so complex artwork is simplified." : "",
  ];
}

function mediaNotes(from: string, to: string, a: FormatFacts, b: FormatFacts): string[] {
  const A = label(from);
  const B = label(to);
  return [
    VIDEO.has(from) && b.kind === "audio" ? "Only the audio track is kept." : "",
    VIDEO.has(from) && to === "gif" ? "The clip becomes an animated GIF with no sound." : "",
    VIDEO.has(from) && VIDEO.has(to) ? `FFmpeg re-encodes the video into ${B}’s standard codecs; picture and sound carry over.` : "",
    to === "webm" ? "Encoded with VP8 video and Vorbis audio, tuned for speed." : "",
    a.compression === "lossy" && b.compression === "lossless" ? `Lossless ${B} can’t restore detail that ${A} already removed, but nothing more is lost.` : "",
    a.compression === "lossless" && b.compression === "lossy" ? `${B} is compressed, so the file gets much smaller with a small loss in quality.` : "",
    a.compression === "lossy" && b.compression === "lossy" ? "Re-encoding one lossy format into another loses a little more quality, so keep the original if you can." : "",
  ];
}

const SLIDES = new Set(["pptx", "ppt", "key"]);

function structure(from: string): string {
  const A = label(from);
  if (SLIDES.has(from)) return `The text on each ${A} slide becomes part of a flowing document. Slide designs, pictures and layout aren’t kept.`;
  if (from === "md") return "Markdown headings, lists, tables, quotes and code blocks map straight to the new format.";
  if (from === "html") return "The page structure (headings, lists, tables and links) carries over. CSS styling, scripts and images don’t.";
  if (from === "txt") return "Plain text is laid out as clean paragraphs.";
  if (from === "pdf") return "Text is pulled out of the PDF and rebuilt as headings and paragraphs. The original page layout and images aren’t kept.";
  return `Headings, paragraphs, lists, tables, quotes and bold or italic text in the ${A} carry over. Exact page layout, images and page styles don’t.`;
}

function textNotes(from: string, to: string, a: FormatFacts, b: FormatFacts): string[] {
  return [
    TEXTUAL.has(a.kind) && (TEXTUAL.has(b.kind) || to === "txt" || to === "md") ? structure(from) : "",
    to === "pdf" && (TEXTUAL.has(a.kind) || SHEETS.has(a.kind)) ? "The PDF uses built-in Helvetica and Courier fonts, so characters outside Western European text become “?”." : "",
    IWORK.has(from) ? "Body text, slides and table cells are read. Floating text boxes and grouped shapes are skipped." : "",
    a.kind === "ebook" && from !== "epub" ? "DRM-protected books can’t be opened." : "",
    a.kind === "comic book" ? "Every page of the comic goes into one PDF." : "",
    SHEETS.has(a.kind) && to === "csv" ? "CSV holds one table, so only the first sheet is kept. Values carry over; formulas and formatting don’t." : "",
    SHEETS.has(a.kind) && (to === "xlsx" || to === "json") ? "Every sheet carries over as plain values; formulas and formatting don’t." : "",
  ];
}

function otherNotes(from: string, to: string, a: FormatFacts): string[] {
  return [
    a.kind === "archive" ? `Every file is unpacked and repacked into a ${label(to)} archive.` : "",
    from === "tar.gz" ? "Symbolic and hard links are skipped; regular files carry over." : "",
    a.kind === "font" && to === "woff2" ? "The font is compressed for the web; glyphs and outlines stay the same." : "",
    a.kind === "font" && to === "ttf" ? "Web compression is removed so desktop apps can install the font." : "",
  ];
}

export function notes(pair: Pair): string[] {
  const a = facts[pair.from]!;
  const b = facts[pair.to]!;
  return [...imageNotes(pair.from, pair.to, a, b), ...mediaNotes(pair.from, pair.to, a, b), ...textNotes(pair.from, pair.to, a, b), ...otherNotes(pair.from, pair.to, a)].filter(Boolean);
}

export function related(pair: Pair): Pair[] {
  return pairs.filter((other) => other !== pair && (other.from === pair.from || other.to === pair.to || other.from === pair.to)).slice(0, 8);
}
