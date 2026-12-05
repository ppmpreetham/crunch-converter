export interface Loading {
  engine: string;
  loaded: number;
  total: number;
  ready: boolean;
}

type Listener = (state: Loading) => void;

const states = new Map<string, Loading>();
const listeners = new Set<Listener>();

export function report(state: Loading): void {
  states.set(state.engine, state);
  listeners.forEach((listener) => listener(state));
}

export function watch(listener: Listener): () => void {
  listeners.add(listener);
  states.forEach((state) => listener(state));
  return () => listeners.delete(listener);
}

export function isReady(engine: string): boolean {
  return states.get(engine)?.ready ?? false;
}
