import type { Lens, Settings, View } from './types';

async function json<T>(r: Response): Promise<T> {
  const body = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error((body as { error?: string }).error ?? r.statusText);
  return body as T;
}

export const api = {
  view: (view: string, lens: Lens, flow?: string, group?: string) =>
    fetch(`/api/view?view=${encodeURIComponent(view)}&lens=${lens}${flow ? `&flow=${encodeURIComponent(flow)}` : ''}${group ? `&group=${group}` : ''}`).then(json<View>),
  ops: (ops: unknown[], source = 'web') =>
    fetch('/api/ops', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ops, source }) }).then(
      json<{ changes: string[] }>,
    ),
  undo: () => fetch('/api/undo', { method: 'POST' }).then(json),
  redo: () => fetch('/api/redo', { method: 'POST' }).then(json),
  decide: (id: number, accept: boolean) => fetch(`/api/suggestions/${id}/${accept ? 'accept' : 'reject'}`, { method: 'POST' }).then(json),
  settings: (s: Settings) =>
    fetch('/api/settings', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify(s) }).then(json<Settings>),
  say: (text: string, speaker: string) =>
    fetch('/api/transcript', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ text, speaker, source: 'keyboard' }),
    }).then(json),
  exportText: (format: string, view?: string) =>
    fetch(`/api/export?format=${format}${view ? `&view=${encodeURIComponent(view)}` : ''}`).then((r) => r.text()),
};

export type ServerMessage =
  | { type: 'hello'; file: string; state: ModelMessage; settings: Settings; suggestions: import('./types').Suggestion[]; transcript: import('./types').Segment[]; sharedView?: string }
  | ModelMessage
  | { type: 'segment'; segment: import('./types').Segment }
  | { type: 'suggestions'; suggestions: import('./types').Suggestion[] }
  | { type: 'navigate'; view: string; speaker?: string }
  | { type: 'settings'; settings: Settings }
  | { type: 'error'; message: string };

export interface ModelMessage {
  type: 'model';
  version: number;
  model: import('./types').Model;
  lint: import('./types').Issue[];
  source: string;
  changes: string[];
  canUndo: boolean;
  canRedo: boolean;
}

/** Reconnecting WebSocket to the server's live hub. */
export function connect(onMessage: (m: ServerMessage) => void, onStatus: (up: boolean) => void): { send: (v: unknown) => void; close: () => void } {
  let ws: WebSocket | null = null;
  let closed = false;
  let retry = 500;
  const open = () => {
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    ws = new WebSocket(`${proto}://${location.host}/api/ws`);
    ws.onopen = () => {
      retry = 500;
      onStatus(true);
    };
    ws.onmessage = (e) => onMessage(JSON.parse(e.data));
    ws.onclose = () => {
      onStatus(false);
      if (!closed) setTimeout(open, (retry = Math.min(retry * 2, 8000)));
    };
  };
  open();
  return {
    send: (v) => ws?.readyState === WebSocket.OPEN && ws.send(JSON.stringify(v)),
    close: () => {
      closed = true;
      ws?.close();
    },
  };
}
