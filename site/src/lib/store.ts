import offline from "../data/offline.json";
import { base } from "./paths";
import { offlineCache } from "./site";

type Progress = (loaded: number) => void;

const hashes = new Map(offline.files.map((file) => [file.path, file.hash]));

export const assetUrl = (path: string): string => new URL(`${base}${path}?v=${hashes.get(path) ?? offline.version}`, self.location.origin).href;

async function open(): Promise<Cache | undefined> {
  try {
    return "caches" in self ? await caches.open(offlineCache) : undefined;
  } catch {
    return undefined;
  }
}

async function drain(body: ReadableStream<Uint8Array>, progress: Progress): Promise<Uint8Array<ArrayBuffer>> {
  const reader = body.getReader();
  const chunks: Uint8Array[] = [];
  let loaded = 0;
  for (let chunk = await reader.read(); !chunk.done; chunk = await reader.read()) {
    chunks.push(chunk.value);
    loaded += chunk.value.byteLength;
    progress(loaded);
  }
  const bytes = new Uint8Array(loaded);
  chunks.reduce((offset, part) => (bytes.set(part, offset), offset + part.byteLength), 0);
  return bytes;
}

export async function stored(path: string): Promise<boolean> {
  const cache = await open();
  return Boolean(await cache?.match(assetUrl(path)));
}

export async function load(path: string, progress: Progress = () => undefined): Promise<Uint8Array<ArrayBuffer>> {
  const url = assetUrl(path);
  const cache = await open();
  const hit = await cache?.match(url);
  if (hit) {
    const bytes = new Uint8Array(await hit.arrayBuffer());
    progress(bytes.byteLength);
    return bytes;
  }
  const response = await fetch(url);
  if (!response.ok || !response.body) {
    throw new Error(`${path} could not be downloaded (${response.status})`);
  }
  const bytes = await drain(response.body, progress);
  const type = response.headers.get("Content-Type") ?? "application/octet-stream";
  await cache?.put(url, new Response(bytes.slice(), { headers: { "Content-Type": type } })).catch(() => undefined);
  return bytes;
}

export async function moduleUrl(path: string): Promise<string> {
  return URL.createObjectURL(new Blob([await load(path)], { type: "text/javascript" }));
}
