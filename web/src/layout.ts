// Turns a computed view into positioned shapes with ELK. Layout is
// deterministic: the same view always gives the same picture, so people can
// build a mental map of it.

import ELK from 'elkjs/lib/elk.bundled.js';
import type { ElkExtendedEdge, ElkNode } from 'elkjs/lib/elk-api';
import type { View, ViewEdge, ViewNode } from './types';

const elk = new ELK();

export const NODE_W = 248;
export const DESC_LINE = 16;
export const MAX_DESC_LINES = 3;

export interface Point {
  x: number;
  y: number;
}

export interface PlacedNode {
  node: ViewNode;
  x: number;
  y: number;
  w: number;
  h: number;
  descLines: string[];
  depth: number;
}

export interface PlacedEdge {
  edge: ViewEdge;
  points: Point[];
  label?: { x: number; y: number; w: number; h: number };
}

export interface Layout {
  nodes: PlacedNode[];
  edges: PlacedEdge[];
  width: number;
  height: number;
}

let ctx: CanvasRenderingContext2D | null = null;
export function measure(text: string, font: string): number {
  if (!ctx) ctx = document.createElement('canvas').getContext('2d');
  if (!ctx) return text.length * 7;
  ctx.font = font;
  return ctx.measureText(text).width;
}

export const FONT = `'Inter Variable', 'Inter', ui-sans-serif, system-ui, -apple-system, 'Segoe UI', sans-serif`;

export function wrap(text: string, width: number, font: string, maxLines: number): string[] {
  const words = text.split(/\s+/).filter(Boolean);
  const lines: string[] = [];
  let line = '';
  for (const w of words) {
    const next = line ? `${line} ${w}` : w;
    if (measure(next, font) <= width || !line) line = next;
    else {
      lines.push(line);
      line = w;
      if (lines.length === maxLines) break;
    }
  }
  if (lines.length < maxLines && line) lines.push(line);
  else if (lines.length === maxLines && line) {
    let last = lines[maxLines - 1];
    while (measure(`${last}…`, font) > width && last.length > 1) last = last.slice(0, -1);
    lines[maxLines - 1] = `${last.trimEnd()}…`;
  }
  return lines;
}

// Vertical rhythm of a node card (baselines, relative to the card's content top).
export const KIND_Y = 25;
export const NAME_Y = 50;
export const TECH_Y = 68;

/** Extra space at the top of a shape (person head, cylinder cap, window bar). */
export function shapeTop(n: ViewNode): number {
  if (n.kind === 'person') return 20;
  if (n.type === 'database' || n.type === 'cache' || n.type === 'repository') return 10;
  if (n.type === 'webapp' || n.type === 'desktop') return 14;
  return 0;
}

/** Terms show their synonyms and the words to avoid on an extra line. */
export function hasLexicon(n: ViewNode): boolean {
  return n.kind === 'term' && ((n.aliases?.length ?? 0) > 0 || (n.avoid?.length ?? 0) > 0);
}

/** Baseline of the line after name and technology. */
export function lexiconY(n: ViewNode): number {
  return (n.technology ? TECH_Y : NAME_Y) + 19;
}

export function descStart(n: ViewNode): number {
  return (n.technology ? TECH_Y : NAME_Y) + 22 + (hasLexicon(n) ? 17 : 0);
}

export function nodeWidth(n: ViewNode): number {
  if (n.kind === 'term') return 222;
  if (n.kind === 'context') return 272;
  return NODE_W;
}

function nodeSize(n: ViewNode): { w: number; h: number; descLines: string[] } {
  const w = nodeWidth(n);
  const descLines = n.description ? wrap(n.description, w - 32, `12px ${FONT}`, n.kind === 'term' ? 4 : MAX_DESC_LINES) : [];
  const last = hasLexicon(n) ? lexiconY(n) : n.technology ? TECH_Y : NAME_Y;
  const body = descLines.length ? descStart(n) + (descLines.length - 1) * DESC_LINE + 18 : last + 20;
  const extra = n.zoom ? 14 : 0;
  const h = shapeTop(n) + body + extra + (n.type === 'database' || n.type === 'cache' ? 8 : 0);
  return { w, h: n.kind === 'term' ? Math.max(h, 120) : h, descLines };
}

function labelSize(e: ViewEdge): { width: number; height: number } {
  const l = e.label ?? '';
  const t = e.technology ? `[${e.technology}]` : '';
  const w = Math.max(l ? measure(l, `500 11.5px ${FONT}`) : 0, t ? measure(t, `10.5px ${FONT}`) : 0);
  // context-map edges carry U/D badges at their ends: keep them apart
  const minW = e.edgeKind === 'context-map' ? 90 : 0;
  return { width: Math.max(minW, Math.min(Math.ceil(w) + 18, 220)), height: (l ? 17 : 0) + (t ? 14 : 0) + 8 };
}

export async function layoutView(view: View): Promise<Layout> {
  const strategic = view.key === 'contextmap';
  const sizes = new Map(view.nodes.map((n) => [n.id, nodeSize(n)]));
  const elkNodes = new Map<string, ElkNode>();
  const root: ElkNode = {
    id: '__root',
    layoutOptions: {
      'elk.algorithm': 'layered',
      'elk.direction': 'DOWN',
      'elk.hierarchyHandling': 'INCLUDE_CHILDREN',
      'elk.edgeRouting': 'ORTHOGONAL',
      'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX',
      'elk.layered.considerModelOrder.strategy': 'NODES_AND_EDGES',
      'elk.spacing.nodeNode': strategic ? '90' : '56',
      'elk.layered.spacing.nodeNodeBetweenLayers': strategic ? '130' : '88',
      'elk.spacing.edgeNode': '28',
      'elk.spacing.edgeEdge': '18',
      'elk.layered.spacing.edgeNodeBetweenLayers': '28',
      'elk.spacing.edgeLabel': '6',
      'elk.edgeLabels.placement': 'CENTER',
      'elk.padding': '[top=24,left=24,bottom=24,right=24]',
      'org.eclipse.elk.json.edgeCoords': 'ROOT',
      'org.eclipse.elk.json.shapeCoords': 'ROOT',
    },
    children: [],
    edges: [],
  };
  for (const n of view.nodes) {
    const s = sizes.get(n.id)!;
    elkNodes.set(
      n.id,
      n.isBoundary
        ? { id: n.id, layoutOptions: { 'elk.padding': '[top=60,left=28,bottom=28,right=28]' }, children: [] }
        : { id: n.id, width: s.w, height: s.h },
    );
  }
  for (const n of view.nodes) {
    const parent = n.boundary ? elkNodes.get(n.boundary) : root;
    (parent ?? root).children!.push(elkNodes.get(n.id)!);
  }
  root.edges = view.edges.map(
    (e): ElkExtendedEdge => ({
      id: e.id,
      sources: [e.from],
      targets: [e.to],
      labels: e.label || e.technology ? [{ id: `${e.id}#label`, text: e.label ?? '', ...labelSize(e) }] : [],
    }),
  );

  const out = await elk.layout(root);

  const placed: PlacedNode[] = [];
  const nodeById = new Map(view.nodes.map((n) => [n.id, n]));
  const visit = (en: ElkNode, depth: number) => {
    for (const c of en.children ?? []) {
      const n = nodeById.get(c.id)!;
      placed.push({ node: n, x: c.x ?? 0, y: c.y ?? 0, w: c.width ?? 0, h: c.height ?? 0, descLines: sizes.get(n.id)!.descLines, depth });
      visit(c, depth + 1);
    }
  };
  visit(out, 0);

  const edgeById = new Map(view.edges.map((e) => [e.id, e]));
  const edges: PlacedEdge[] = [];
  const collect = (en: ElkNode) => {
    for (const e of (en.edges ?? []) as ElkExtendedEdge[]) {
      const ve = edgeById.get(e.id);
      if (!ve) continue;
      const pts: Point[] = [];
      for (const s of e.sections ?? []) {
        pts.push(s.startPoint, ...(s.bendPoints ?? []), s.endPoint);
      }
      const l = e.labels?.[0];
      edges.push({ edge: ve, points: pts, label: l ? { x: l.x ?? 0, y: l.y ?? 0, w: l.width ?? 0, h: l.height ?? 0 } : undefined });
    }
    for (const c of en.children ?? []) collect(c);
  };
  collect(out);

  // Boundaries first (outer to inner), then nodes.
  placed.sort((a, b) => Number(b.node.isBoundary) - Number(a.node.isBoundary) || a.depth - b.depth);
  return { nodes: placed, edges, width: out.width ?? 0, height: out.height ?? 0 };
}
