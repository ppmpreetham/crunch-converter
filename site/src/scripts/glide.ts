const finePointer = matchMedia("(hover: hover) and (pointer: fine)");

type Style = "fill" | "ring";

function place(container: HTMLElement, highlight: HTMLElement, item: HTMLElement, instant: boolean): void {
  const box = container.getBoundingClientRect();
  const target = item.getBoundingClientRect();
  const x = target.left - box.left - container.clientLeft + container.scrollLeft;
  const y = target.top - box.top - container.clientTop + container.scrollTop;
  highlight.toggleAttribute("data-instant", instant);
  highlight.style.width = `${target.width}px`;
  highlight.style.height = `${target.height}px`;
  highlight.style.transform = `translate(${x}px, ${y}px)`;
  highlight.toggleAttribute("data-visible", true);
}

export function mountGlide(container: HTMLElement, selector: string, style: Style = "fill"): void {
  const highlight = Object.assign(document.createElement("span"), { className: "glide" });
  highlight.setAttribute("aria-hidden", "true");
  container.setAttribute("data-glide", style);
  container.addEventListener("pointerover", (event) => {
    if (event.pointerType !== "mouse" || !finePointer.matches) return;
    const item = (event.target as Element).closest<HTMLElement>(selector);
    if (!item || !container.contains(item)) return;
    const fresh = !highlight.isConnected || !highlight.hasAttribute("data-visible");
    if (!highlight.isConnected) container.prepend(highlight);
    if (fresh) {
      place(container, highlight, item, true);
      void highlight.offsetWidth;
      highlight.removeAttribute("data-instant");
      return;
    }
    place(container, highlight, item, false);
  });
  container.addEventListener("pointerleave", () => highlight.removeAttribute("data-visible"));
}
