import { base } from "./paths";
import { categories, edges, format, inCategory, label, readable, title, type FormatInfo } from "./catalog";

export interface Page {
  slug: string;
  heading: string;
  lead: string;
  from: string | undefined;
  category: string | undefined;
  groups: { category: string; formats: FormatInfo[] }[];
  chipsHeading: string;
  chipsLead: string;
}


export const converterLink = (extension: string): string => `${base}${extension}-converter`;

const conjunction = new Intl.ListFormat("en", { style: "long", type: "conjunction" });

function list(names: string[]): string {
  const shown = names.slice(0, 3).map(label);
  const rest = names.length - shown.length;
  return conjunction.format(rest > 0 ? [...shown, `${rest} more`] : shown);
}

export function readableIn(category: string): FormatInfo[] {
  return inCategory(category).filter((info) => readable(info.extension));
}

export function categoryPage(category: string): Page {
  const formats = readableIn(category);
  return {
    slug: `${category}-converter`,
    heading: `${title(category)} Converter`,
    lead: `Convert ${category} files right in your browser. We support ${list(formats.map((info) => info.extension))}. Nothing ever gets uploaded.`,
    from: undefined,
    category,
    groups: [{ category, formats }],
    chipsHeading: `${title(category)} converters`,
    chipsLead: `Every ${category} format we support. Pick one to open its own converter.`,
  };
}

export function formatPage(extension: string): Page {
  const info = format(extension);
  const targets = edges(extension).map(([to]) => to);
  const category = info?.category ?? categories[0] ?? "document";
  return {
    slug: `${extension}-converter`,
    heading: `${label(extension)} Converter`,
    lead: `Turn ${label(extension)} files into ${list(targets)} without uploading anything. Pick a format, drop your file and you’re done.`,
    from: extension,
    category,
    groups: [{ category, formats: readableIn(category) }],
    chipsHeading: `${title(category)} converters`,
    chipsLead: `Other ${category} formats we can convert. Each one has its own page.`,
  };
}

export function pages(): Page[] {
  const families = categories.filter((category) => readableIn(category).length > 0).map(categoryPage);
  const singles = categories.flatMap(readableIn).map((info) => formatPage(info.extension));
  return [...families, ...singles];
}
