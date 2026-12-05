export type Slot = "from" | "to";

export interface Selection {
  from: string | undefined;
  to: string | undefined;
}

type Listener = (selection: Selection) => void;

const selection: Selection = { from: undefined, to: undefined };
const listeners = new Set<Listener>();

export function current(): Selection {
  return { ...selection };
}

export function choose(slot: Slot, extension: string | undefined): void {
  selection[slot] = extension;
  listeners.forEach((listener) => listener(current()));
}

export function subscribe(listener: Listener): void {
  listeners.add(listener);
  listener(current());
}
