import { load, moduleUrl } from "./store";

interface EngineModule {
  default: (options: { module_or_path: BufferSource }) => Promise<unknown>;
  convert: (input: Uint8Array, from: string, to: string) => Uint8Array;
}

type Request =
  | { id: number; kind: "load"; domain: string }
  | { id: number; kind: "convert"; domain: string; bytes: Uint8Array; from: string; to: string };

const scope = self as unknown as Worker;
const modules = new Map<string, Promise<EngineModule>>();

async function instantiate(domain: string): Promise<EngineModule> {
  const [glue, bytes] = await Promise.all([
    moduleUrl(`wasm/${domain}/engine.js`).then((url) => import(/* @vite-ignore */ url) as Promise<EngineModule>),
    load(`wasm/${domain}/engine_bg.wasm`, (loaded) => scope.postMessage({ kind: "progress", domain, loaded })),
  ]);
  await glue.default({ module_or_path: bytes });
  scope.postMessage({ kind: "ready", domain });
  return glue;
}

function engine(domain: string): Promise<EngineModule> {
  const existing = modules.get(domain);
  if (existing) {
    return existing;
  }
  const created = instantiate(domain).catch((error: unknown) => {
    modules.delete(domain);
    throw error;
  });
  modules.set(domain, created);
  return created;
}

scope.onmessage = async ({ data }: MessageEvent<Request>) => {
  try {
    const module = await engine(data.domain);
    if (data.kind === "load") {
      scope.postMessage({ kind: "done", id: data.id });
      return;
    }
    const output = module.convert(data.bytes, data.from, data.to);
    scope.postMessage({ kind: "done", id: data.id, output }, [output.buffer]);
  } catch (error) {
    scope.postMessage({ kind: "failed", id: data.id, message: error instanceof Error ? error.message : String(error) });
  }
};
