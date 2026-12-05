import { FFMPEG, edges, format, type Engine } from "./catalog";

export interface Hop {
  from: string;
  to: string;
  engines: Engine[];
}

export type Plan = Hop[];

interface Candidate {
  node: string;
  cost: number;
  plan: Plan;
}

const MAX_HOPS = 3;
const HOP_COST = 100;
const CATEGORY_COST = 10;
const FFMPEG_COST = 1;

const cache = new Map<string, Map<string, Plan>>();

function cost(from: string, to: string, engines: Engine[]): number {
  const crossing = format(from)?.category === format(to)?.category ? 0 : CATEGORY_COST;
  return HOP_COST + crossing + (engines[0] === FFMPEG ? FFMPEG_COST : 0);
}

function cheapest(open: Candidate[]): Candidate | undefined {
  const index = open.reduce((best, candidate, at) => (candidate.cost < (open[best]?.cost ?? Infinity) ? at : best), 0);
  return open.splice(index, 1)[0];
}

function search(from: string): Map<string, Plan> {
  const settled = new Map<string, Plan>();
  const open: Candidate[] = [{ node: from, cost: 0, plan: [] }];
  for (let next = cheapest(open); next; next = cheapest(open)) {
    if (settled.has(next.node)) {
      continue;
    }
    settled.set(next.node, next.plan);
    if (next.plan.length === MAX_HOPS) {
      continue;
    }
    const { node, plan } = next;
    edges(node)
      .filter(([to]) => !settled.has(to))
      .forEach(([to, engines]) => open.push({ node: to, cost: next.cost + cost(node, to, engines), plan: [...plan, { from: node, to, engines }] }));
  }
  settled.delete(from);
  return settled;
}

export function plans(from: string): Map<string, Plan> {
  const known = cache.get(from) ?? search(from);
  cache.set(from, known);
  return known;
}

export function via(plan: Plan): string[] {
  return plan.slice(0, -1).map((hop) => hop.to);
}

export function domains(plan: Plan): Engine[] {
  return [...new Set(plan.map((hop) => hop.engines[0]).filter((engine): engine is Engine => engine !== undefined))];
}
