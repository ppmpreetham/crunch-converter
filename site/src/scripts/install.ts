import offline from "../data/offline.json";
import { base } from "../lib/paths";
import { installKey } from "../lib/site";
import { load, stored } from "../lib/store";

interface InstallEvent extends Event {
  prompt(): Promise<void>;
}

interface View {
  heading: HTMLElement;
  text: HTMLElement;
  ios: HTMLElement;
  progress: HTMLProgressElement;
  actions: HTMLElement;
  start: HTMLButtonElement;
  choices: HTMLInputElement[];
}

type File = (typeof offline.files)[number];

const DELAY = 4000;
const CLOSE_AFTER = 2600;
const MEGABYTE = 1_000_000;
const engines = [...new Set(offline.files.map((file) => file.engine))];

let deferred: InstallEvent | undefined;

window.addEventListener("beforeinstallprompt", (event) => {
  event.preventDefault();
  deferred = event as InstallEvent;
});

const standalone = (): boolean => matchMedia("(display-mode: standalone)").matches;
const apple = (): boolean => /iPad|iPhone|iPod/.test(navigator.userAgent) || (navigator.maxTouchPoints > 1 && /Macintosh/.test(navigator.userAgent));
const megabytes = (bytes: number): string => `${Math.max(1, Math.round(bytes / MEGABYTE))} MB`;
const bytesOf = (files: File[]): number => files.reduce((sum, file) => sum + file.size, 0);

function remember(value: string): void {
  try {
    localStorage.setItem(installKey, value);
  } catch {}
}

function remembered(): boolean {
  try {
    return localStorage.getItem(installKey) !== null;
  } catch {
    return true;
  }
}

async function savedEngines(): Promise<Set<string>> {
  const results = await Promise.all(
    engines.map(async (engine) => {
      const files = offline.files.filter((file) => file.engine === engine);
      const hits = await Promise.all(files.map((file) => stored(file.path)));
      return hits.every(Boolean) ? [engine] : [];
    }),
  );
  return new Set(results.flat());
}

function parts(element: HTMLElement): View {
  const find = <T extends HTMLElement>(selector: string) => element.querySelector<T>(selector)!;
  return {
    heading: find("[data-install-heading]"),
    text: find("[data-install-text]"),
    ios: find("[data-install-ios]"),
    progress: find<HTMLProgressElement>("[data-install-progress]"),
    actions: find("[data-install-actions]"),
    start: find<HTMLButtonElement>("[data-install-start]"),
    choices: [...element.querySelectorAll<HTMLInputElement>("[data-engine-choice]")],
  };
}

function pending(view: View, saved: Set<string>): File[] {
  const wanted = new Set(view.choices.filter((choice) => choice.checked && !saved.has(choice.value)).map((choice) => choice.value));
  return offline.files.filter((file) => wanted.has(file.engine));
}

function refresh(view: View, saved: Set<string>): void {
  view.choices.forEach((choice) => {
    const isSaved = saved.has(choice.value);
    choice.disabled = isSaved;
    choice.checked = isSaved || choice.checked;
    choice.closest("label")?.toggleAttribute("data-saved", isSaved);
  });
  const size = bytesOf(pending(view, saved));
  view.start.disabled = size === 0;
  view.start.textContent = size === 0 ? "Nothing to download" : `Download ${megabytes(size)}`;
}

function close(element: HTMLElement): void {
  element.toggleAttribute("data-leaving", true);
  element.addEventListener("transitionend", () => element.toggleAttribute("hidden", true), { once: true });
}

function finish(element: HTMLElement, view: View, complete: boolean): void {
  remember(complete ? "done" : "partial");
  element.toggleAttribute("data-busy", false);
  view.heading.textContent = complete ? "Crunch is ready offline" : "Your converters are saved";
  view.progress.hidden = true;
  const prompt = deferred;
  if (prompt) {
    view.text.textContent = "Add Crunch to your device to open it like an app.";
    view.start.disabled = false;
    view.start.textContent = "Install app";
    view.start.onclick = () => void prompt.prompt().finally(() => close(element));
    view.actions.hidden = false;
    return;
  }
  view.text.textContent = complete ? "Every converter is saved on this device. It opens instantly from now on." : "The converters you picked open instantly from now on.";
  view.ios.hidden = !apple();
  setTimeout(() => close(element), apple() ? CLOSE_AFTER * 3 : CLOSE_AFTER);
}

async function start(element: HTMLElement, view: View): Promise<void> {
  const files = pending(view, await savedEngines());
  const total = bytesOf(files);
  view.actions.hidden = true;
  view.ios.hidden = true;
  view.progress.hidden = false;
  view.heading.textContent = "Downloading Crunch";
  element.toggleAttribute("data-busy", true);
  try {
    let done = 0;
    for (const file of files) {
      await load(file.path, (loaded) => {
        view.progress.value = (done + loaded) / total;
        view.text.textContent = `${megabytes(done + loaded)} of ${megabytes(total)}`;
      });
      done += file.size;
    }
    finish(element, view, (await savedEngines()).size === engines.length);
  } catch {
    element.toggleAttribute("data-busy", false);
    view.heading.textContent = "Download stopped";
    view.text.textContent = "Check your connection and try again. Anything already saved is kept.";
    view.progress.hidden = true;
    view.start.textContent = "Try again";
    view.actions.hidden = false;
  }
}

async function register(): Promise<boolean> {
  if (!import.meta.env.PROD || !("serviceWorker" in navigator)) return false;
  await navigator.serviceWorker.register(`${base}sw.js`, { scope: base });
  return true;
}

export async function mountInstall(element: HTMLElement): Promise<void> {
  const view = parts(element);
  element.querySelectorAll<HTMLButtonElement>("[data-install-dismiss]").forEach((button) =>
    button.addEventListener("click", () => {
      remember("dismissed");
      close(element);
    }),
  );
  view.start.onclick = () => void start(element, view);
  const ready = await register().catch(() => false);
  const saved = await savedEngines();
  view.choices.forEach((choice) => choice.addEventListener("change", () => refresh(view, saved)));
  refresh(view, saved);
  if (!ready || standalone() || remembered() || saved.size === engines.length) return;
  view.ios.hidden = !apple();
  setTimeout(() => {
    element.hidden = false;
  }, DELAY);
}
