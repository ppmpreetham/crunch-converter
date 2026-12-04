import init, { convert } from "./pkg/crunch_wasm.js";

const ready = init();

self.onmessage = async ({ data: { id, bytes, from, to } }) => {
  await ready;
  try {
    const output = convert(bytes, from, to);
    self.postMessage({ id, output }, [output.buffer]);
  } catch (error) {
    self.postMessage({ id, error: String(error?.message ?? error) });
  }
};
