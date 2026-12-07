// Mirrors the JSON produced by speculos-core.

export type Kind = 'person' | 'system' | 'container' | 'component';
export type Status = 'existing' | 'proposed' | 'deprecated' | 'removed';
export type Interaction = 'sync' | 'async' | 'data';
export type Lens = 'all' | 'current' | 'target';

export interface Element {
  id: string;
  kind: Kind;
  name: string;
  type?: string;
  description?: string;
  technology?: string;
  /** Logo: a technology name or an image URL. */
  icon?: string;
  team?: string;
  status?: Status;
  external?: boolean;
  tags?: string[];
  parent?: string;
  /** Bounded context. */
  context?: string;
}

export type SubdomainType = 'core' | 'supporting' | 'generic';
export type ContextPattern =
  | 'partnership'
  | 'shared-kernel'
  | 'customer-supplier'
  | 'conformist'
  | 'anticorruption-layer'
  | 'open-host-service'
  | 'published-language'
  | 'separate-ways';
export type TermKind = 'concept' | 'entity' | 'value-object' | 'aggregate' | 'domain-event' | 'command' | 'policy' | 'service' | 'read-model' | 'role';
export const TERM_KINDS: TermKind[] = ['aggregate', 'entity', 'value-object', 'domain-event', 'command', 'policy', 'read-model', 'service', 'role', 'concept'];
export const CONTEXT_PATTERNS: ContextPattern[] = [
  'open-host-service',
  'published-language',
  'customer-supplier',
  'conformist',
  'anticorruption-layer',
  'partnership',
  'shared-kernel',
  'separate-ways',
];

export interface BoundedContext {
  id: string;
  name: string;
  type?: SubdomainType;
  description?: string;
  team?: string;
  namespace?: string;
}

export interface ContextRelation {
  upstream: string;
  downstream: string;
  patterns: ContextPattern[];
  description?: string;
}

export interface TermRelation {
  verb: string;
  to: string;
  cardinality?: string;
}

export interface Term {
  id: string;
  name: string;
  context?: string;
  kind?: TermKind;
  definition?: string;
  aliases?: string[];
  avoid?: string[];
  aggregate?: string;
  isA?: string;
  relations?: TermRelation[];
  mapsTo?: string[];
  implementedBy?: string[];
}

export interface Relationship {
  id: string;
  from: string;
  to: string;
  label?: string;
  technology?: string;
  interaction?: Interaction;
  status?: Status;
}

export interface FlowStep {
  from: string;
  to: string;
  label?: string;
}

export interface Flow {
  id: string;
  name: string;
  description?: string;
  steps: FlowStep[];
}

export interface Model {
  name: string;
  description?: string;
  elements: Element[];
  relationships: Relationship[];
  flows: Flow[];
  namespace?: string;
  contexts?: BoundedContext[];
  context_map?: ContextRelation[];
  terms?: Term[];
}

export interface Issue {
  severity: 'error' | 'warning' | 'info';
  rule: string;
  target?: string;
  message: string;
}

export interface ViewNode extends Omit<Element, 'kind'> {
  /** person, system, container, component, context, term or aggregate (a boundary) */
  kind: Kind | 'context' | 'term' | 'aggregate';
  aliases?: string[];
  avoid?: string[];
  boundary?: string | null;
  isBoundary: boolean;
  childCount: number;
  zoom?: string | null;
}

export interface ViewEdge {
  id: string;
  from: string;
  to: string;
  label?: string | null;
  technology?: string | null;
  interaction: Interaction;
  status: Status;
  relationships: string[];
  derived: boolean;
  /** relationship, association, is-a, translation, context-map */
  edgeKind?: 'relationship' | 'association' | 'is-a' | 'translation' | 'context-map';
  upstream?: string[];
  downstream?: string[];
}

export interface FlowHighlight {
  index: number;
  edge?: string | null;
  from: string;
  to: string;
  label?: string | null;
}

export interface View {
  key: string;
  title: string;
  subtitle: string;
  lens: Lens;
  nodes: ViewNode[];
  edges: ViewEdge[];
  breadcrumbs: { view: string; label: string }[];
  parentView?: string | null;
  flow?: FlowHighlight[];
  /** Present when the view was diffed against a base revision. */
  diff?: ViewDiff;
}

/** How a node or edge differs from the base; `inside`: changes at a lower level. */
export type Change = 'added' | 'removed' | 'changed' | 'inside';
export interface NodeChange {
  change: Change;
  fields?: { field: string; old?: string | null; new?: string | null }[];
  inside?: number;
}
export interface ViewDiff {
  nodes: Record<string, NodeChange>;
  edges: Record<string, Change>;
}

export interface Segment {
  id: number;
  source: string;
  speaker: string;
  text: string;
  at: number;
}

export interface Suggestion {
  id: number;
  source: 'rules' | 'llm';
  speaker: string;
  text: string;
  summary: string[];
  ops: unknown[];
  status: 'pending' | 'applied' | 'rejected' | 'failed';
  error?: string;
  at: number;
}

export interface Settings {
  interpreter: 'off' | 'rules' | 'llm' | 'hybrid';
  autoApply: boolean;
  ollamaUrl: string;
  ollamaModel: string;
  voiceUrl: string;
}

export const ARCHETYPES: Record<Kind, string[]> = {
  person: ['person', 'team', 'role'],
  system: ['system'],
  container: ['service', 'webapp', 'mobile', 'desktop', 'cli', 'database', 'cache', 'queue', 'topic', 'storage', 'function', 'gateway', 'batch', 'file', 'library'],
  component: ['component', 'module', 'controller', 'repository', 'worker', 'ui', 'adapter', 'store'],
};

export function archetypeOf(e: { type?: string; kind: string }): string {
  if (e.type) return e.type;
  return ({ person: 'person', system: 'system', container: 'service', component: 'component' } as Record<string, string>)[e.kind] ?? e.kind;
}
