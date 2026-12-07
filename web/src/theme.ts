import type { Kind, Model, Status, SubdomainType, TermKind } from './types';

// The visual language follows the domain model. Bounded contexts own a
// colour (warm and vivid for the core domain, cool for supporting
// subdomains, muted for generic ones), and the terms of the ubiquitous
// language are drawn as EventStorming sticky notes.

export type ColorBy = 'context' | 'level' | 'team' | 'status';

export const LEVEL: Record<Kind, string> = {
  person: 'var(--level-person)',
  system: 'var(--level-system)',
  container: 'var(--level-container)',
  component: 'var(--level-component)',
};
// CSS variables, so light mode gets darker values; SVG export resolves them.
export const EXTERNAL = 'var(--external)';
export const NO_CONTEXT = '#56627a';

export const STATUS: Record<Status, string> = {
  existing: 'var(--status-existing)',
  proposed: 'var(--status-proposed)',
  deprecated: 'var(--status-deprecated)',
  removed: 'var(--status-removed)',
};

/** EventStorming colours: events orange, commands blue, aggregates yellow, policies lilac, read models green. */
export const TERM_COLORS: Record<TermKind, string> = {
  'domain-event': '#ff9f43',
  command: '#4aa3ff',
  aggregate: '#ffd84d',
  policy: '#c18cff',
  'read-model': '#5ee39a',
  role: '#fff3a0',
  entity: '#ffc46b',
  'value-object': '#9be7c4',
  service: '#6fd6e8',
  concept: '#cfd6e4',
};

export const TERM_LABEL: Record<TermKind, string> = {
  'domain-event': 'Domain event',
  command: 'Command',
  aggregate: 'Aggregate',
  policy: 'Policy',
  'read-model': 'Read model',
  role: 'Role',
  entity: 'Entity',
  'value-object': 'Value object',
  service: 'Domain service',
  concept: 'Concept',
};

const CONTEXT_PALETTE: Record<SubdomainType, string[]> = {
  core: ['#ff7a45', '#f5508f', '#ffb020', '#ff5d5d'],
  supporting: ['#38bdf8', '#a78bfa', '#2dd4bf', '#818cf8', '#4ade80'],
  generic: ['#9aa7bd', '#b3a99a', '#8fa3a8'],
};

export const SUBDOMAIN_LABEL: Record<SubdomainType, string> = {
  core: 'Core domain',
  supporting: 'Supporting',
  generic: 'Generic',
};

const TEAM_PALETTE = ['#f472b6', '#a78bfa', '#60a5fa', '#34d399', '#fbbf24', '#fb923c', '#22d3ee', '#c084fc', '#4ade80', '#f87171'];

export function hashColor(s: string): string {
  let h = 0;
  for (const c of s) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return TEAM_PALETTE[h % TEAM_PALETTE.length];
}

/** How to colour things: the mode, and what the domain model says about each element. */
export interface Paint {
  by: ColorBy;
  /** colour of a bounded context */
  contexts: Map<string, string>;
  /** effective bounded context of an element (own or inherited) */
  elementContext: Map<string, string>;
}

export function makePaint(model: Model | null, by: ColorBy): Paint {
  const contexts = new Map<string, string>();
  const used: Record<SubdomainType, number> = { core: 0, supporting: 0, generic: 0 };
  for (const c of model?.contexts ?? []) {
    const t = c.type ?? 'supporting';
    const pal = CONTEXT_PALETTE[t];
    contexts.set(c.id, pal[used[t]++ % pal.length]);
  }
  const elementContext = new Map<string, string>();
  const byId = new Map((model?.elements ?? []).map((e) => [e.id, e]));
  for (const e of model?.elements ?? []) {
    let cur: typeof e | undefined = e;
    while (cur && !cur.context) cur = cur.parent ? byId.get(cur.parent) : undefined;
    if (cur?.context) elementContext.set(e.id, cur.context);
  }
  return { by, contexts, elementContext };
}

interface Paintable {
  id: string;
  kind: string;
  type?: string;
  team?: string;
  status?: Status;
  external?: boolean;
  context?: string;
}

export function accent(e: Paintable, paint: Paint): string {
  if (e.kind === 'term') return TERM_COLORS[(e.type as TermKind) ?? 'concept'] ?? TERM_COLORS.concept;
  if (e.kind === 'aggregate') return TERM_COLORS.aggregate;
  if (e.kind === 'context') return paint.contexts.get(e.context ?? e.id) ?? NO_CONTEXT;
  const by = paint.by;
  if (by === 'team') return e.team ? hashColor(e.team) : '#475569';
  if (by === 'status') return e.status && e.status !== 'existing' ? STATUS[e.status] : LEVEL.container;
  if (e.external) return EXTERNAL;
  if (by === 'context' && e.kind !== 'person') {
    const c = paint.elementContext.get(e.id) ?? e.context;
    return c ? paint.contexts.get(c) ?? NO_CONTEXT : NO_CONTEXT;
  }
  return LEVEL[e.kind as Kind] ?? LEVEL.container;
}

export const SPEAKER_COLORS = ['#f472b6', '#60a5fa', '#34d399', '#fbbf24', '#a78bfa', '#fb923c', '#22d3ee', '#f87171'];
export function speakerColor(name: string): string {
  let h = 7;
  for (const c of name) h = (h * 33 + c.charCodeAt(0)) >>> 0;
  return SPEAKER_COLORS[h % SPEAKER_COLORS.length];
}
