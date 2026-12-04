import init, { detect, targets } from "./pkg/crunch_wasm.js";

const ready = init();
const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
const pending = new Map();
let nextId = 0;

worker.onmessage = ({ data: { id, output, error } }) => {
  const { resolve, reject } = pending.get(id);
  pending.delete(id);
  error ? reject(new Error(error)) : resolve(output);
};

function convertNative(file, from, to) {
  return file.arrayBuffer().then((buffer) => new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    worker.postMessage({ id, bytes: new Uint8Array(buffer), from, to }, [buffer]);
  }));
}

async function convertWith(engine, file, from, target, report) {
  if (engine === "native") {
    return convertNative(file, from, target.extension);
  }
  report("Loading ffmpeg…");
  const { transcode } = await import("./media.js");
  return transcode(file, from, target, (percent) => report(`Converting… ${percent}%`));
}

async function convertFile(file, from, target, report) {
  const failures = [];
  for (const engine of target.engines) {
    try {
      return await convertWith(engine, file, from, target, report);
    } catch (error) {
      failures.push(error?.message || String(error));
    }
  }
  throw new Error(failures.join(" · "));
}

function outputName(file, from, to) {
  const base = file.name.slice(0, file.name.length - from.length - 1) || file.name;
  return `${base}.${to}`;
}

function fillTargets(select, list) {
  const groups = Map.groupBy(list, (target) => target.category);
  select.replaceChildren(...[...groups].map(([category, items]) => {
    const group = document.createElement("optgroup");
    group.label = category;
    group.append(...items.map((target) => new Option(target.extension, target.extension)));
    return group;
  }));
}

function addRow(file) {
  const row = document.querySelector("#row").content.firstElementChild.cloneNode(true);
  const select = row.querySelector("select");
  const button = row.querySelector(".go");
  const result = row.querySelector(".result");
  const from = detect(file.name);
  const list = from ? targets(from) : [];
  row.querySelector(".name").textContent = file.name;
  row.querySelector(".from").textContent = from ?? "unknown";
  fillTargets(select, list);
  select.disabled = button.disabled = list.length === 0;
  if (list.length === 0) {
    result.textContent = from ? `No converter reads ${from} yet.` : "This file type is not recognised.";
    result.classList.add("error");
  }

  const report = (text) => {
    result.classList.remove("error");
    result.textContent = text;
  };

  row.convert = async () => {
    if (button.disabled) {
      return;
    }
    const target = list.find((item) => item.extension === select.value);
    button.disabled = true;
    report("Converting…");
    try {
      const output = await convertFile(file, from, target, report);
      const link = document.createElement("a");
      link.href = URL.createObjectURL(new Blob([output]));
      link.download = outputName(file, from, target.extension);
      link.textContent = `Download ${link.download}`;
      result.replaceChildren(link);
    } catch (error) {
      result.textContent = error.message || "The conversion failed.";
      result.classList.add("error");
    } finally {
      button.disabled = false;
    }
  };
  button.addEventListener("click", row.convert);
  document.querySelector("#queue").append(row);
}

async function addFiles(files) {
  const status = document.querySelector("#status");
  status.textContent = "Loading the converter�";
  await ready;
  [...files].forEach(addRow);
  document.querySelector("#queue-section").hidden = false;
  status.textContent = `${files.length} file(s) added.`;
}

const drop = document.querySelector("#drop");
const picker = document.querySelector("#picker");
picker.addEventListener("change", async () => {
  await addFiles([...picker.files]);
  picker.value = "";
});
drop.addEventListener("dragover", (event) => {
  event.preventDefault();
  drop.classList.add("over");
});
drop.addEventListener("dragleave", () => drop.classList.remove("over"));
drop.addEventListener("drop", (event) => {
  event.preventDefault();
  drop.classList.remove("over");
  addFiles(event.dataTransfer.files);
});
document.querySelector("#convert-all").addEventListener("click", async () => {
  for (const row of document.querySelectorAll("#queue .row")) {
    await row.convert();
  }
});
