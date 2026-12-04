import { FFmpeg } from "./vendor/ffmpeg/index.js";
import { fetchFile, toBlobURL } from "./vendor/util/index.js";

const LOG_LINES = 4;

let loading;

function load() {
  loading ??= (async () => {
    const ffmpeg = new FFmpeg();
    const base = new URL("./vendor/core/", import.meta.url).href;
    await ffmpeg.load({
      coreURL: await toBlobURL(`${base}ffmpeg-core.js`, "text/javascript"),
      wasmURL: await toBlobURL(`${base}ffmpeg-core.wasm`, "application/wasm"),
    });
    return ffmpeg;
  })();
  return loading;
}

export async function transcode(file, from, target, onProgress) {
  const ffmpeg = await load();
  const input = `input.${from}`;
  const output = `output.${target.extension}`;
  const logs = [];
  const progress = ({ progress }) => onProgress(Math.round(progress * 100));
  const log = ({ message }) => logs.push(message) > LOG_LINES && logs.shift();
  ffmpeg.on("progress", progress);
  ffmpeg.on("log", log);
  try {
    await ffmpeg.writeFile(input, await fetchFile(file));
    const code = await ffmpeg.exec(["-i", input, ...target.arguments, output]);
    if (code !== 0) {
      throw new Error(`ffmpeg stopped with code ${code}: ${logs.join(" ")}`);
    }
    return await ffmpeg.readFile(output);
  } catch (error) {
    ffmpeg.terminate();
    loading = undefined;
    throw error;
  } finally {
    ffmpeg.off("progress", progress);
    ffmpeg.off("log", log);
    await Promise.allSettled([ffmpeg.deleteFile(input), ffmpeg.deleteFile(output)]);
  }
}
