import { label } from "../lib/catalog";
import { run } from "../lib/pipeline";
import type { Plan } from "../lib/planner";
import { spinner } from "../lib/spinner";

function outputName(name: string, from: string, to: string): string {
  const stem = name.toLowerCase().endsWith(`.${from}`) ? name.slice(0, -from.length - 1) : name.replace(/\.[^.]+$/, "");
  return `${stem}.${to}`;
}

export async function convertFile(element: HTMLElement, file: File, from: string | undefined, plan: Plan | undefined): Promise<void> {
  const status = element.querySelector<HTMLElement>("[data-status]")!;
  const button = element.querySelector<HTMLButtonElement>("[data-convert]")!;
  status.classList.remove("error");
  const target = plan?.at(-1)?.to;
  if (!from || !plan || !target) {
    status.textContent = "Choose a format to convert to.";
    return;
  }
  button.disabled = true;
  try {
    const output = await run(new Uint8Array(await file.arrayBuffer()), plan, (message) => {
      const working = Object.assign(document.createElement("span"), { className: "working" });
      working.append(spinner(16), message);
      status.replaceChildren(working);
    });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([output.slice()]));
    link.download = outputName(file.name, from, target);
    const icon = element.closest("[data-dropzone]")?.querySelector<HTMLTemplateElement>("[data-download-icon]");
    link.append(...(icon ? [icon.content.cloneNode(true)] : []), `Download ${label(target)}`);
    status.replaceChildren(link);
  } catch (error) {
    status.textContent = error instanceof Error ? error.message : String(error);
    status.classList.add("error");
  } finally {
    button.disabled = false;
  }
}
