import { FFmpeg } from "@ffmpeg/ffmpeg";
import { FFMPEG, ffmpegArguments } from "./catalog";
import offline from "../data/offline.json";
import { report } from "./loading";
import { load } from "./store";

const LOG_LINES = 4;
const CORE = "vendor/ffmpeg-core/";

let loading: Promise<FFmpeg> | undefined;

const pieces = (file: string) => offline.files.filter((entry) => entry.path === `${CORE}${file}` || entry.path.startsWith(`${CORE}${file}.part`));

async function blob(file: string, type: string, share: number, offset: number): Promise<string> {
  const files = pieces(file);
  const size = Math.max(files.reduce((sum, entry) => sum + entry.size, 0), 1);
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  let done = 0;
  for (const entry of files) {
    chunks.push(
      await load(entry.path, (received) => {
        report({ engine: FFMPEG, loaded: offset + Math.min((done + received) / size, 1) * share, total: 1, ready: false });
      }),
    );
    done += entry.size;
  }
  return URL.createObjectURL(new Blob(chunks, { type }));
}

async function create(): Promise<FFmpeg> {
  const ffmpeg = new FFmpeg();
  const coreURL = await blob("ffmpeg-core.js", "text/javascript", 0.02, 0);
  const wasmURL = await blob("ffmpeg-core.wasm", "application/wasm", 0.98, 0.02);
  await ffmpeg.load({ coreURL, wasmURL });
  report({ engine: FFMPEG, loaded: 1, total: 1, ready: true });
  return ffmpeg;
}

export function warmMedia(): Promise<FFmpeg> {
  loading ??= create().catch((error: unknown) => {
    loading = undefined;
    throw error;
  });
  return loading;
}

export async function transcode(bytes: Uint8Array, from: string, to: string): Promise<Uint8Array> {
  const ffmpeg = await warmMedia();
  const input = `input.${from}`;
  const output = `output.${to}`;
  const logs: string[] = [];
  const log = ({ message }: { message: string }) => logs.push(message) > LOG_LINES && logs.shift();
  ffmpeg.on("log", log);
  try {
    await ffmpeg.writeFile(input, bytes);
    const code = await ffmpeg.exec(["-i", input, ...(ffmpegArguments[to] ?? []), output]);
    if (code !== 0) {
      throw new Error(`ffmpeg stopped with code ${code}: ${logs.join(" ")}`);
    }
    const result = await ffmpeg.readFile(output);
    return typeof result === "string" ? new TextEncoder().encode(result) : result;
  } catch (error) {
    ffmpeg.terminate();
    loading = undefined;
    throw error;
  } finally {
    ffmpeg.off("log", log);
    await Promise.allSettled([ffmpeg.deleteFile(input), ffmpeg.deleteFile(output)]);
  }
}
