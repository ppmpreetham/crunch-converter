import sizes from "../data/engines.json";
import { report } from "./loading";

const totals: Record<string, number> = sizes;

type Reply =
  | { kind: "progress"; domain: string; loaded: number }
  | { kind: "ready"; domain: string }
  | { kind: "done"; id: number; output?: Uint8Array }
  | { kind: "failed"; id: number; message: string };

interface Pending {
  resolve: (output: Uint8Array) => void;
  reject: (error: Error) => void;
}

let worker: Worker | undefined;
let nextId = 0;
const pending = new Map<number, Pending>();

function receive({ data }: MessageEvent<Reply>): void {
  if (data.kind === "progress") {
    report({ engine: data.domain, loaded: data.loaded, total: totals[data.domain] ?? 0, ready: false });
    return;
  }
  if (data.kind === "ready") {
    report({ engine: data.domain, loaded: 1, total: 1, ready: true });
    return;
  }
  const request = pending.get(data.id);
  pending.delete(data.id);
  if (data.kind === "failed") {
    request?.reject(new Error(data.message));
  } else {
    request?.resolve(data.output ?? new Uint8Array());
  }
}

function connect(): Worker {
  worker ??= new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  worker.onmessage = receive;
  return worker;
}

function send(message: Record<string, unknown>, transfer: Transferable[] = []): Promise<Uint8Array> {
  return new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    connect().postMessage({ ...message, id }, transfer);
  });
}

export function warmNative(domain: string): Promise<unknown> {
  return send({ kind: "load", domain });
}

export function convertNative(domain: string, bytes: Uint8Array, from: string, to: string): Promise<Uint8Array> {
  return send({ kind: "convert", domain, bytes, from, to }, [bytes.buffer]);
}
