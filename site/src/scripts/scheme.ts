const KEY = "color-scheme";
const SYSTEM = "light dark";

type Scheme = "light" | "dark";

const system = matchMedia("(prefers-color-scheme: dark)");

function meta(): HTMLMetaElement | null {
  return document.querySelector('meta[name="color-scheme"]');
}

function systemScheme(): Scheme {
  return system.matches ? "dark" : "light";
}

function rendered(): Scheme {
  const content = meta()?.content;
  return content === "light" || content === "dark" ? content : systemScheme();
}

function apply(stored: string | null): void {
  const element = meta();
  if (element) {
    element.content = stored ?? SYSTEM;
  }
}

function store(target: Scheme): void {
  const keep = target === systemScheme() ? null : target;
  apply(keep);
  try {
    if (keep) {
      localStorage.setItem(KEY, keep);
    } else {
      localStorage.removeItem(KEY);
    }
  } catch {
    return;
  }
}

export function mountSchemeToggle(button: HTMLButtonElement): void {
  button.addEventListener("click", () => store(rendered() === "dark" ? "light" : "dark"));
  window.addEventListener("storage", (event) => {
    if (event.key === KEY) {
      apply(event.newValue);
    }
  });
}
