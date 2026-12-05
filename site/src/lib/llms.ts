import { categories, formatCount, label, title } from "./catalog";
import { base } from "./paths";
import { readableIn } from "./pages";
import { plans, via } from "./planner";
import { pairs } from "./pairs";
import { author, authorSite, cloudConvertFormats, name, repository, summary } from "./site";

type Link = (path: string) => string;

export const linker =
  (site: URL | undefined): Link =>
  (path) =>
    new URL(`${base}${path}`, site).href;

const families = () => categories.map((category) => ({ category, formats: readableIn(category) })).filter((family) => family.formats.length > 0);

const facts = (link: Link): string[] => [
  "## Key facts",
  "",
  `- ${name} is a free, open-source file converter that runs entirely in the web browser.`,
  "- Files are converted on the user's own device with WebAssembly. They are never uploaded to a server.",
  `- It handles ${formatCount} file extensions across ${families().length} categories: documents, images, video, audio, spreadsheets, presentations, ebooks, archives, vectors, CAD and fonts.`,
  "- When no direct converter exists, it chains two or three converters automatically, for example DOCX to PDF to PNG.",
  "- Only the engine a conversion needs is downloaded, and it is saved on the device so it never downloads again. The whole app can be saved for offline use and installed as a PWA.",
  "- There are no accounts, limits, cookies, analytics or ads.",
  `- It is built by [${author}](${authorSite}) and released under the MIT license: ${repository}`,
  `- Privacy policy: ${link("privacy")}`,
];

const questions = (link: Link): string[] => [
  "## Common questions",
  "",
  `### Is ${name} free?`,
  "Yes. Every conversion is free, with no sign-up, no daily limit and no watermark.",
  "",
  "### Are my files uploaded?",
  "No. Conversion runs inside the browser tab using WebAssembly, so files never leave the device. It also works offline once the engines are saved.",
  "",
  `### How is it different from CloudConvert?`,
  `CloudConvert uploads files to its servers and its free plan allows 10 conversions a day. ${name} converts locally with no limits. It lists ${formatCount} extensions, compared with the ${cloudConvertFormats} CloudConvert lists. CloudConvert keeps exact document page layout and offers a paid API; ${name} keeps document structure (headings, lists, tables) rather than exact layout.`,
  "",
  "### Can it convert between formats that have no direct converter?",
  "Yes. It plans the shortest chain of up to three converters, such as DOCX to PDF to PNG, and runs them one after another.",
  "",
  "### What is the largest file it can handle?",
  "There is no fixed limit. The practical limit is the memory available to the browser on the user's device.",
  "",
  "### How do I convert a file?",
  `Open ${link("")} or a format page such as ${link("png-converter")}, pick the target format, drop or select the file, then download the result.`,
];

export function llmsSummary(site: URL | undefined): string {
  const link = linker(site);
  const converters = families().map(
    ({ category, formats }) => `- [${title(category)} converter](${link(`${category}-converter`)}): ${formats.map((format) => label(format.extension)).join(", ")}`,
  );
  return [
    `# ${name}`,
    "",
    `> ${summary} ${formatCount} file extensions, converted locally with WebAssembly and never uploaded.`,
    "",
    ...facts(link),
    "",
    "## Converters",
    "",
    ...converters,
    "",
    ...questions(link),
    "",
    "## Popular conversions",
    "",
    pairs.map((pair) => `[${label(pair.from)} to ${label(pair.to)}](${link(pair.slug)})`).join(", "),
    "",
    "## More",
    "",
    `- [Every format and what it converts to](${link("llms-full.txt")})`,
    `- [Home](${link("")}): converter for every format`,
    `- [Privacy policy](${link("privacy")})`,
    `- [Source code](${repository})`,
    "",
  ].join("\n");
}

export function llmsFull(site: URL | undefined): string {
  const link = linker(site);
  const sections = families().flatMap(({ category, formats }) => [
    `## ${title(category)}`,
    "",
    ...formats.map((format) => {
      const targets = [...plans(format.extension).entries()];
      const direct = targets.filter(([, plan]) => via(plan).length === 0).map(([to]) => label(to));
      const chained = targets.filter(([, plan]) => via(plan).length > 0).map(([to]) => label(to));
      const aliases = format.aliases.length > 0 ? ` (also ${format.aliases.map(label).join(", ")})` : "";
      return `- [${label(format.extension)}${aliases}](${link(`${format.extension}-converter`)}): to ${direct.join(", ")}${chained.length > 0 ? `; through chained converters to ${chained.join(", ")}` : ""}`;
    }),
    "",
  ]);
  return [`# ${name}: every format`, "", `> What each of the ${formatCount} supported file extensions converts to. Every conversion runs in the browser; files are never uploaded.`, "", ...sections].join("\n");
}
