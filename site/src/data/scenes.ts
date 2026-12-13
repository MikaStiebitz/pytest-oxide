// Build-time data for the landing page scenes.

function random(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export interface Block {
  name: string;
  weight: number;
  naive: { lane: number; x: number };
  packed: { lane: number; x: number };
}

/** Test files with skewed durations, split round-robin and then packed longest first. */
export function schedule(files = 40, lanes = 5) {
  const rand = random(7);
  const weights = Array.from({ length: files }, () => {
    const r = rand();
    return r > 0.9 ? 6 + rand() * 4 : r > 0.65 ? 2 + rand() * 2.5 : 0.6 + rand() * 1.2;
  });

  const naiveLoad = Array(lanes).fill(0);
  const naive = weights.map((w, i) => {
    const lane = i % lanes;
    const x = naiveLoad[lane];
    naiveLoad[lane] += w;
    return { lane, x };
  });

  const packedLoad = Array(lanes).fill(0);
  const packed: { lane: number; x: number }[] = Array(files);
  [...weights.keys()]
    .sort((a, b) => weights[b] - weights[a])
    .forEach((i) => {
      const lane = packedLoad.indexOf(Math.min(...packedLoad));
      packed[i] = { lane, x: packedLoad[lane] };
      packedLoad[lane] += weights[i];
    });

  const span = Math.max(...naiveLoad);
  const blocks: Block[] = weights.map((w, i) => ({
    name: `test_${String(i + 1).padStart(2, "0")}.py`,
    weight: w / span,
    naive: { lane: naive[i].lane, x: naive[i].x / span },
    packed: { lane: packed[i].lane, x: packed[i].x / span },
  }));
  return { blocks, lanes, naiveEnd: 1, packedEnd: Math.max(...packedLoad) / span };
}

export interface GraphNode {
  id: string;
  label: string;
  col: number;
  row: number;
}

// Imports point from the importer to the imported module.
const modules: GraphNode[] = [
  { id: "models", label: "models.py", col: 0, row: 0 },
  { id: "pricing", label: "pricing.py", col: 0, row: 1 },
  { id: "utils", label: "utils.py", col: 0, row: 2 },
  { id: "auth", label: "auth.py", col: 1, row: 0 },
  { id: "cart", label: "cart.py", col: 1, row: 1 },
  { id: "mail", label: "mail.py", col: 1, row: 2 },
];

const tests: GraphNode[] = [
  "test_models",
  "test_auth",
  "test_api",
  "test_pricing",
  "test_discounts",
  "test_cart",
  "test_checkout",
  "test_mail",
  "test_utils",
].map((id, row) => ({ id, label: `${id}.py`, col: 2, row }));

const imports: [string, string][] = [
  ["auth", "models"],
  ["cart", "models"],
  ["cart", "pricing"],
  ["mail", "utils"],
  ["test_models", "models"],
  ["test_auth", "auth"],
  ["test_api", "auth"],
  ["test_pricing", "pricing"],
  ["test_discounts", "pricing"],
  ["test_cart", "cart"],
  ["test_checkout", "cart"],
  ["test_checkout", "mail"],
  ["test_mail", "mail"],
  ["test_utils", "utils"],
];

/** The example import graph, with the order in which a change to `changed` spreads. */
export function graph(changed = "pricing") {
  const nodes = [...modules, ...tests];
  const depth = new Map<string, number>([[changed, 0]]);
  const queue = [changed];
  while (queue.length) {
    const id = queue.shift()!;
    for (const [from, to] of imports) {
      if (to === id && !depth.has(from)) {
        depth.set(from, depth.get(id)! + 1);
        queue.push(from);
      }
    }
  }
  const edges = imports.map(([from, to]) => ({
    from,
    to,
    step: depth.has(from) && depth.has(to) && depth.get(from)! === depth.get(to)! + 1 ? depth.get(from)! : null,
  }));
  return {
    nodes: nodes.map((n) => ({ ...n, step: depth.get(n.id) ?? null })),
    edges,
    changed,
    affected: tests.filter((t) => depth.has(t.id)).length,
    total: tests.length,
  };
}
