import { categories, detect, format, label, title } from "../lib/catalog";
import { warm } from "../lib/pipeline";
import { plans, via, type Plan } from "../lib/planner";
import { mountEngines } from "./engines";
import { current, subscribe } from "./selection";

interface Row {
  element: HTMLElement;
  file: File;
  from: string | undefined;
  routes: Map<string, Plan>;
  select: HTMLSelectElement;
}

const PLACEHOLDER = "";

function size(bytes: number): string {
  const units = ["B", "KB", "MB", "GB"];
  const power = Math.min(Math.floor(Math.log(Math.max(bytes, 1)) / Math.log(1024)), units.length - 1);
  return `${(bytes / 1024 ** power).toFixed(power === 0 ? 0 : 1)} ${units[power]}`;
}

function fill(select: HTMLSelectElement, routes: Map<string, Plan>): void {
  const placeholder = new Option("Convert to…", PLACEHOLDER, true, true);
  placeholder.disabled = true;
  const groups = categories
    .map((category) => {
      const group = document.createElement("optgroup");
      group.label = title(category);
      [...routes]
        .filter(([extension]) => format(extension)?.category === category)
        .forEach(([extension, plan]) => {
          const hops = via(plan);
          group.append(new Option(hops.length > 0 ? `${label(extension)} · via ${hops.map(label).join(", ")}` : label(extension), extension));
        });
      return group;
    })
    .filter((group) => group.children.length > 0);
  select.replaceChildren(placeholder, ...groups);
}

function adopt(row: Row, target: string | undefined): void {
  if (target && row.select.value === PLACEHOLDER && row.routes.has(target)) {
    row.select.value = target;
    row.select.dispatchEvent(new Event("change"));
  }
}

function build(template: HTMLTemplateElement, file: File): Row {
  const element = template.content.firstElementChild!.cloneNode(true) as HTMLElement;
  const from = detect(file.name);
  const routes = from ? plans(from) : new Map<string, Plan>();
  const select = element.querySelector<HTMLSelectElement>("[data-target]")!;
  element.querySelector("[data-badge]")!.textContent = from ?? "?";
  element.querySelector("[data-name]")!.textContent = file.name;
  element.querySelector("[data-size]")!.textContent = size(file.size);
  fill(select, routes);
  const row: Row = { element, file, from, routes, select };
  if (routes.size === 0) {
    select.disabled = true;
    element.querySelector<HTMLButtonElement>("[data-convert]")!.disabled = true;
    const status = element.querySelector<HTMLElement>("[data-status]")!;
    status.textContent = from ? `No converter reads ${label(from)} yet.` : "This file type is not recognised.";
    status.classList.add("error");
  }
  select.addEventListener("change", () => {
    const plan = routes.get(select.value);
    if (plan) {
      mountEngines(element.querySelector("[data-engines]")!, plan);
      warm(plan).catch(() => undefined);
    }
  });
  return row;
}

export function mountQueue(root: HTMLElement): void {
  const template = root.querySelector<HTMLTemplateElement>("[data-row]")!;
  const list = root.querySelector<HTMLElement>("[data-rows]")!;
  const rows = new Set<Row>();
  const refresh = () => {
    root.querySelector<HTMLElement>("[data-empty]")!.hidden = rows.size > 0;
    root.querySelector<HTMLElement>("[data-queue]")!.hidden = rows.size === 0;
    root.querySelector("[data-summary]")!.textContent = `${rows.size} file${rows.size === 1 ? "" : "s"}`;
  };
  const add = (files: Iterable<File>) => {
    [...files].forEach((file) => {
      const row = build(template, file);
      rows.add(row);
      list.append(row.element);
      row.element.querySelector("[data-remove]")!.addEventListener("click", () => {
        rows.delete(row);
        row.element.remove();
        refresh();
      });
      row.element.querySelector("[data-convert]")!.addEventListener("click", () => convertRow(row));
      adopt(row, current().to);
    });
    refresh();
  };
  root.querySelectorAll<HTMLInputElement>("[data-input]").forEach((input) =>
    input.addEventListener("change", () => {
      add(input.files ?? []);
      input.value = "";
    }),
  );
  root.addEventListener("dragover", (event) => {
    event.preventDefault();
    root.classList.add("over");
  });
  root.addEventListener("dragleave", () => root.classList.remove("over"));
  root.addEventListener("drop", (event) => {
    event.preventDefault();
    root.classList.remove("over");
    add(event.dataTransfer?.files ?? []);
  });
  root.querySelector("[data-convert-all]")!.addEventListener("click", async () => {
    for (const row of rows) {
      await convertRow(row);
    }
  });
  subscribe((selection) => rows.forEach((row) => adopt(row, selection.to)));
}

async function convertRow(row: Row): Promise<void> {
  const { convertFile } = await import("./convert");
  await convertFile(row.element, row.file, row.from, row.routes.get(row.select.value));
}
