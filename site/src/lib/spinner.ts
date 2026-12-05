const NAMESPACE = "http://www.w3.org/2000/svg";
export const RADII = [10.5, 7, 3.5];

export const dash = (radius: number): string => `${(Math.PI * radius) / 2} ${(Math.PI * radius * 3) / 2}`;

function arc(radius: number, index: number): SVGCircleElement {
  const circle = document.createElementNS(NAMESPACE, "circle");
  Object.entries({ cx: "12", cy: "12", r: String(radius), "stroke-dasharray": dash(radius) }).forEach(([key, value]) =>
    circle.setAttribute(key, value),
  );
  circle.style.setProperty("--step", String(index));
  return circle;
}

export function spinner(size = 16): SVGSVGElement {
  const svg = document.createElementNS(NAMESPACE, "svg");
  Object.entries({ class: "cascade", width: String(size), height: String(size), viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round", "aria-hidden": "true" }).forEach(
    ([key, value]) => svg.setAttribute(key, value),
  );
  svg.append(...RADII.map(arc));
  return svg;
}
