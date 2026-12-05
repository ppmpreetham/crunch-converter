import { FFMPEG, label, type Engine } from "./catalog";
import { convertNative, warmNative } from "./native";
import type { Hop, Plan } from "./planner";

export type Step = (message: string) => void;

function warmEngine(engine: Engine): Promise<unknown> {
  return engine === FFMPEG ? import("./media").then(({ warmMedia }) => warmMedia()) : warmNative(engine);
}

export function warm(plan: Plan): Promise<unknown> {
  const first = plan.map((hop) => hop.engines[0]).filter((engine): engine is Engine => engine !== undefined);
  return Promise.all([...new Set(first)].map(warmEngine));
}

async function runHop(hop: Hop, engine: Engine, bytes: Uint8Array): Promise<Uint8Array> {
  if (engine === FFMPEG) {
    const { transcode } = await import("./media");
    return transcode(bytes, hop.from, hop.to);
  }
  return convertNative(engine, bytes.slice(), hop.from, hop.to);
}

async function hop(current: Uint8Array, step: Hop, report: Step): Promise<Uint8Array> {
  const failures: string[] = [];
  for (const engine of step.engines) {
    report(`Converting ${label(step.from)} to ${label(step.to)}…`);
    try {
      return await runHop(step, engine, current);
    } catch (error) {
      failures.push(error instanceof Error ? error.message : String(error));
    }
  }
  throw new Error(failures.join(" · ") || "The conversion failed.");
}

export async function run(input: Uint8Array, plan: Plan, report: Step): Promise<Uint8Array> {
  let bytes = input;
  for (const step of plan) {
    bytes = await hop(bytes, step, report);
  }
  return bytes;
}
