import { categories, edges, formats, label, readable, title, type FormatInfo } from "../lib/catalog";
import { plans, via, type Plan } from "../lib/planner";
import { choose, current, subscribe, type Slot } from "./selection";
import { mountGlide } from "./glide";

interface Option {
  format: FormatInfo;
  plan: Plan | undefined;
}

interface View {
  root: HTMLElement;
  panel: HTMLElement;
  search: HTMLInputElement;
  categories: HTMLElement;
  grid: HTMLElement;
  slot: Slot;
  category: string | undefined;
}

const targetsOfAnything = new Set(formats.flatMap((format) => edges(format.extension).map(([to]) => to)));

function options(slot: Slot): Option[] {
  const { from } = current();
  if (slot === "from") {
    return formats.filter((format) => readable(format.extension)).map((format) => ({ format, plan: undefined }));
  }
  const reachable = from ? plans(from) : undefined;
  return formats
    .filter((format) => (reachable ? reachable.has(format.extension) : targetsOfAnything.has(format.extension)))
    .map((format) => ({ format, plan: reachable?.get(format.extension) }));
}

function chip(view: View, option: Option): HTMLButtonElement {
  const button = document.createElement("button");
  const hops = option.plan ? via(option.plan) : [];
  button.type = "button";
  button.className = `chip picker-chip${hops.length > 0 ? " via" : ""}`;
  button.textContent = label(option.format.extension);
  button.title = hops.length > 0 ? `Converted through ${hops.map(label).join(" → ")}` : label(option.format.extension);
  button.setAttribute("aria-pressed", String(current()[view.slot] === option.format.extension));
  button.addEventListener("click", () => {
    choose(view.slot, option.format.extension);
    view.panel.hidePopover();
  });
  return button;
}

function categoryButton(view: View, category: string, count: number): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "picker-category";
  button.setAttribute("aria-pressed", String(category === view.category));
  const icon = view.root.querySelector<HTMLTemplateElement>(`template[data-category-icon="${category}"]`)?.content.cloneNode(true);
  button.append(...(icon ? [icon] : []), title(category), Object.assign(document.createElement("span"), { className: "count", textContent: String(count) }));
  button.addEventListener("click", () => {
    view.category = category;
    render(view);
  });
  return button;
}

function render(view: View): void {
  const query = view.search.value.trim().toLowerCase();
  const all = options(view.slot);
  const present = categories.filter((category) => all.some((option) => option.format.category === category));
  view.category = present.includes(view.category ?? "") ? view.category : present[0];
  view.categories.replaceChildren(
    ...present.map((category) => categoryButton(view, category, all.filter((option) => option.format.category === category).length)),
  );
  const shown = query
    ? all.filter(({ format }) => [format.extension, ...format.aliases].some((name) => name.includes(query)))
    : all.filter((option) => option.format.category === view.category);
  const empty = Object.assign(document.createElement("p"), { className: "picker-empty", textContent: "No matching format" });
  view.grid.replaceChildren(...(shown.length > 0 ? shown.map((option) => chip(view, option)) : [empty]));
}

const TRAVEL = 8;
const HALF_TURN = 180;
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

function exchange(): void {
  const { from, to } = current();
  const nextFrom = to && readable(to) ? to : undefined;
  const nextTo = from && (nextFrom ? plans(nextFrom).has(from) : targetsOfAnything.has(from)) ? from : undefined;
  choose("from", nextFrom);
  choose("to", nextTo);
}

function name(faces: HTMLElement[], names: string[]): void {
  faces.forEach((face, index) => face.style.setProperty("view-transition-name", names[index] ?? "none"));
}

function swap(root: HTMLElement, button: HTMLButtonElement): void {
  const turn = Number(button.dataset["turn"] ?? 0) + HALF_TURN;
  button.dataset["turn"] = String(turn);
  button.style.setProperty("--turn", `${turn}deg`);
  const faces = [...root.querySelectorAll<HTMLElement>("[data-face]")];
  if (!document.startViewTransition || reducedMotion.matches) {
    exchange();
    return;
  }
  name(faces, ["swap-a", "swap-b"]);
  const transition = document.startViewTransition(() => {
    exchange();
    name(faces, ["swap-b", "swap-a"]);
  });
  void transition.finished.finally(() => name(faces, []));
}

function reveal(view: View): void {
  const { panel } = view;
  const trigger = view.root.querySelector<HTMLElement>(`[data-slot="${view.slot}"]`)!.getBoundingClientRect();
  const below = panel.offsetTop >= trigger.top;
  const x = Math.min(Math.max(trigger.left + trigger.width / 2 - panel.offsetLeft, 0), panel.offsetWidth);
  panel.style.setProperty("--panel-origin", `${x}px ${below ? 0 : panel.offsetHeight}px`);
  panel.style.setProperty("--panel-from", `${below ? -TRAVEL : TRAVEL}px`);
  requestAnimationFrame(() => panel.toggleAttribute("data-shown", true));
}

function describe(root: HTMLElement): void {
  const { from, to } = current();
  root.querySelectorAll<HTMLElement>("[data-slot]").forEach((slot) => {
    const value = slot.dataset["slot"] === "from" ? from : to;
    slot.querySelector("[data-value]")!.textContent = value ? label(value) : "Any";
  });
  const plan = from && to ? plans(from).get(to) : undefined;
  const route = root.querySelector<HTMLElement>("[data-route]")!;
  route.textContent = plan && plan.length > 1 ? `Converted through ${via(plan).map(label).join(" → ")}` : "";
}

const ANCHOR = "--format-anchor";

function select(view: View, trigger: HTMLElement): void {
  const slot = trigger.dataset["slot"] as Slot;
  const open = view.panel.matches(":popover-open");
  view.root.querySelectorAll<HTMLElement>("[data-slot]").forEach((each) => {
    each.style.setProperty("anchor-name", each === trigger ? ANCHOR : "none");
    each.toggleAttribute("data-open", open && each === trigger);
  });
  if (open && slot === view.slot) return;
  view.slot = slot;
  view.search.value = "";
  const selected = current()[slot];
  view.category = selected ? formats.find((format) => format.extension === selected)?.category : view.category;
  render(view);
}

function wire(view: View): void {
  const { panel, root } = view;
  let focusOnOpen = false;
  panel.style.setProperty("position-anchor", ANCHOR);
  root.querySelectorAll<HTMLButtonElement>("[data-slot]").forEach((trigger) => {
    trigger.addEventListener("click", () => {
      select(view, trigger);
      focusOnOpen = !panel.matches(":popover-open");
      if (!focusOnOpen) view.search.focus();
    });
  });
  panel.addEventListener("interest", (event) => {
    const source = (event as Event & { source?: Element | null }).source;
    if (source instanceof HTMLElement && source.dataset["slot"]) select(view, source);
  });
  panel.addEventListener("beforetoggle", (event) => {
    if ((event as ToggleEvent).newState === "closed") panel.removeAttribute("data-shown");
  });
  panel.addEventListener("toggle", (event) => {
    const open = (event as ToggleEvent).newState === "open";
    if (open) reveal(view);
    root.querySelectorAll<HTMLElement>("[data-slot]").forEach((slot) => {
      slot.toggleAttribute("data-open", open && slot.dataset["slot"] === view.slot);
    });
    if (open && focusOnOpen) view.search.focus();
    focusOnOpen = false;
  });
}

export function mountPicker(root: HTMLElement): void {
  const panel = root.querySelector<HTMLElement>("[popover]")!;
  const view: View = {
    root,
    panel,
    search: root.querySelector("[data-search]")!,
    categories: root.querySelector("[data-categories]")!,
    grid: root.querySelector("[data-grid]")!,
    slot: "from",
    category: root.dataset["category"] || undefined,
  };
  wire(view);
  mountGlide(view.categories, ".picker-category");
  mountGlide(view.grid, ".picker-chip");
  view.search.addEventListener("input", () => render(view));
  const swapButton = root.querySelector<HTMLButtonElement>("[data-swap]");
  swapButton?.addEventListener("click", () => swap(root, swapButton));
  root.querySelector("[data-any]")?.addEventListener("click", () => {
    choose(view.slot, undefined);
    panel.hidePopover();
  });
  subscribe((selection) => {
    if (selection.from && selection.to && !plans(selection.from).has(selection.to)) {
      choose("to", undefined);
      return;
    }
    describe(root);
  });
  const params = new URLSearchParams(location.search);
  choose("from", root.dataset["from"] || params.get("from") || undefined);
  choose("to", root.dataset["to"] || params.get("to") || undefined);
}
