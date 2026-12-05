import { FFMPEG, title } from "../lib/catalog";
import { watch, type Loading } from "../lib/loading";
import { domains, type Plan } from "../lib/planner";
import { spinner } from "../lib/spinner";

const READY_LINGER = 1800;
const detach = new WeakMap<HTMLElement, () => void>();

function megabytes(bytes: number): string {
  return `${(bytes / 1_048_576).toFixed(1)} MB`;
}

function name(engine: string): string {
  return engine === FFMPEG ? "FFmpeg engine" : `${title(engine)} engine`;
}

function line(engine: string): HTMLElement {
  const element = document.createElement("div");
  element.className = "engine";
  element.dataset["engine"] = engine;
  element.append(
    spinner(16),
    Object.assign(document.createElement("span"), { textContent: `Preparing ${name(engine)}` }),
    Object.assign(document.createElement("progress"), { max: 1, value: 0, ariaLabel: `${name(engine)} download` }),
    document.createElement("b"),
  );
  return element;
}

function update(element: HTMLElement, state: Loading): void {
  const [, text, bar, amount] = element.children as unknown as [Element, HTMLElement, HTMLProgressElement, HTMLElement];
  if (state.ready) {
    element.classList.add("ready");
    text.textContent = `${name(state.engine)} ready`;
    bar.value = 1;
    amount.textContent = "";
    setTimeout(() => element.remove(), READY_LINGER);
    return;
  }
  text.textContent = `Downloading ${name(state.engine)}`;
  if (state.total === 0) {
    bar.removeAttribute("value");
    amount.textContent = megabytes(state.loaded);
    return;
  }
  const fraction = Math.min(state.loaded / state.total, 1);
  bar.value = fraction;
  amount.textContent = state.total > 1 ? `${megabytes(Math.min(state.loaded, state.total))} / ${megabytes(state.total)}` : `${Math.round(fraction * 100)}%`;
}

export function mountEngines(container: HTMLElement, plan: Plan): void {
  detach.get(container)?.();
  const lines = new Map(domains(plan).map((engine) => [engine, line(engine)]));
  container.replaceChildren(...lines.values());
  detach.set(
    container,
    watch((state) => {
      const element = lines.get(state.engine);
      if (element?.isConnected) {
        update(element, state);
      }
    }),
  );
}
