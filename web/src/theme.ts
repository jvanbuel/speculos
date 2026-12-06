import type { Element, Kind, Status } from './types';

export type ColorBy = 'level' | 'team' | 'status';

export const LEVEL: Record<Kind, string> = {
  person: '#2dd4bf',
  system: '#a78bfa',
  container: '#60a5fa',
  component: '#22d3ee',
};
export const EXTERNAL = '#94a3b8';

export const STATUS: Record<Status, string> = {
  existing: '#64748b',
  proposed: '#fbbf24',
  deprecated: '#f87171',
  removed: '#475569',
};

const TEAM_PALETTE = ['#f472b6', '#a78bfa', '#60a5fa', '#34d399', '#fbbf24', '#fb923c', '#22d3ee', '#c084fc', '#4ade80', '#f87171'];

export function hashColor(s: string): string {
  let h = 0;
  for (const c of s) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return TEAM_PALETTE[h % TEAM_PALETTE.length];
}

export function accent(e: Element, by: ColorBy): string {
  if (by === 'team') return e.team ? hashColor(e.team) : '#475569';
  if (by === 'status') return e.status && e.status !== 'existing' ? STATUS[e.status] : '#60a5fa';
  if (e.external) return EXTERNAL;
  return LEVEL[e.kind];
}

export const SPEAKER_COLORS = ['#f472b6', '#60a5fa', '#34d399', '#fbbf24', '#a78bfa', '#fb923c', '#22d3ee', '#f87171'];
export function speakerColor(name: string): string {
  let h = 7;
  for (const c of name) h = (h * 33 + c.charCodeAt(0)) >>> 0;
  return SPEAKER_COLORS[h % SPEAKER_COLORS.length];
}
