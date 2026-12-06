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
  team?: string;
  status?: Status;
  external?: boolean;
  tags?: string[];
  parent?: string;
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
}

export interface Issue {
  severity: 'error' | 'warning' | 'info';
  rule: string;
  target?: string;
  message: string;
}

export interface ViewNode extends Element {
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

export function archetypeOf(e: Element): string {
  if (e.type) return e.type;
  return { person: 'person', system: 'system', container: 'service', component: 'component' }[e.kind];
}
