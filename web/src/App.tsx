import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, connect, type ServerMessage } from './api';
import { Canvas, type CanvasHandle } from './Canvas';
import { Icon } from './icons';
import { layoutView, type Layout } from './layout';
import { Inspector, Issues, Outline, VoicePanel } from './panels';
import { LEVEL, EXTERNAL, STATUS, type ColorBy } from './theme';
import type { Issue, Lens, Model, Segment, Settings, Suggestion, View } from './types';

function viewFromHash(): string {
  const h = decodeURIComponent(location.hash.replace(/^#\/?/, ''));
  return h || 'landscape';
}

function availableViews(model: Model): { view: string; title: string; depth: number }[] {
  const out = [{ view: 'landscape', title: 'System landscape', depth: 0 }];
  const hasKids = (id: string) => model.elements.some((e) => e.parent === id);
  for (const s of model.elements.filter((e) => e.kind === 'system' && !e.external)) {
    out.push({ view: `context:${s.id}`, title: `${s.name} context`, depth: 1 });
    if (hasKids(s.id)) out.push({ view: `containers:${s.id}`, title: `${s.name} containers`, depth: 1 });
    for (const c of model.elements.filter((e) => e.parent === s.id && hasKids(e.id))) {
      out.push({ view: `components:${c.id}`, title: `${c.name}`, depth: 2 });
    }
  }
  return out;
}

export default function App() {
  const [model, setModel] = useState<Model | null>(null);
  const [version, setVersion] = useState(0);
  const [lint, setLint] = useState<Issue[]>([]);
  const [undoable, setUndoable] = useState({ undo: false, redo: false });
  const [settings, setSettings] = useState<Settings | null>(null);
  const [transcript, setTranscript] = useState<Segment[]>([]);
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const [connected, setConnected] = useState(false);
  const [file, setFile] = useState('');
  const [toast, setToast] = useState<string | null>(null);

  const [viewKey, setViewKey] = useState(viewFromHash);
  const [lens, setLens] = useState<Lens>('all');
  const [colorBy, setColorBy] = useState<ColorBy>('level');
  const [view, setView] = useState<View | null>(null);
  const [layout, setLayout] = useState<Layout | null>(null);
  const [viewError, setViewError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [tab, setTab] = useState<'inspect' | 'voice' | 'issues'>('inspect');
  const [flowId, setFlowId] = useState<string>('');
  const [flowStep, setFlowStep] = useState(0);

  const canvas = useRef<CanvasHandle>(null);
  const hub = useRef<ReturnType<typeof connect> | null>(null);
  const viewRef = useRef(view);
  viewRef.current = view;

  const flash = useCallback((msg: string) => {
    setToast(msg);
    window.clearTimeout((flash as unknown as { t?: number }).t);
    (flash as unknown as { t?: number }).t = window.setTimeout(() => setToast(null), 3500);
  }, []);

  const navigate = useCallback((v: string) => {
    if (v === '..') v = viewRef.current?.parentView ?? 'landscape';
    location.hash = `/${v}`;
  }, []);

  useEffect(() => {
    const onHash = () => setViewKey(viewFromHash());
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  }, []);

  // Live connection.
  useEffect(() => {
    const onMessage = (m: ServerMessage) => {
      switch (m.type) {
        case 'hello':
          setFile(m.file);
          setModel(m.state.model);
          setVersion(m.state.version);
          setLint(m.state.lint);
          setUndoable({ undo: m.state.canUndo, redo: m.state.canRedo });
          setSettings(m.settings);
          setSuggestions(m.suggestions);
          setTranscript(m.transcript);
          break;
        case 'model':
          setModel(m.model);
          setVersion(m.version);
          setLint(m.lint);
          setUndoable({ undo: m.canUndo, redo: m.canRedo });
          if (m.source !== 'web' && m.changes.length) flash(`${m.source}: ${m.changes.slice(0, 2).join(' · ')}${m.changes.length > 2 ? ` (+${m.changes.length - 2})` : ''}`);
          break;
        case 'segment':
          setTranscript((t) => [...t.slice(-299), m.segment]);
          break;
        case 'suggestions':
          setSuggestions(m.suggestions);
          break;
        case 'navigate':
          navigate(m.view);
          if (m.speaker) flash(`${m.speaker} navigated`);
          break;
        case 'settings':
          setSettings(m.settings);
          break;
        case 'error':
          flash(m.message);
          break;
      }
    };
    hub.current = connect(onMessage, setConnected);
    return () => hub.current?.close();
  }, [flash, navigate]);

  useEffect(() => {
    hub.current?.send({ type: 'view', view: viewKey });
  }, [viewKey, connected]);

  // Compute and lay out the view whenever the model, view or lens changes.
  useEffect(() => {
    if (!model) return;
    let cancelled = false;
    api
      .view(viewKey, lens, flowId || undefined)
      .then(async (v) => {
        const l = await layoutView(v);
        if (cancelled) return;
        setView(v);
        setLayout(l);
        setViewError(null);
      })
      .catch((e) => !cancelled && setViewError(String(e.message ?? e)));
    return () => {
      cancelled = true;
    };
  }, [model, version, viewKey, lens, flowId]);

  // Keyboard shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).closest('input, textarea, select');
      if (typing) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') {
        e.preventDefault();
        (e.shiftKey ? api.redo() : api.undo()).catch(() => {});
      } else if (e.key === 'Escape') setSelected(null);
      else if (e.key === 'f') canvas.current?.fit();
      else if (e.key === 'Backspace' && view?.parentView) navigate(view.parentView);
      else if (flowId && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
        const n = model?.flows.find((f) => f.id === flowId)?.steps.length ?? 0;
        setFlowStep((s) => Math.max(0, Math.min(n, s + (e.key === 'ArrowRight' ? 1 : -1))));
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [view, flowId, model, navigate]);

  const views = useMemo(() => (model ? availableViews(model) : []), [model]);
  const flow = model?.flows.find((f) => f.id === flowId);
  const pendingCount = suggestions.filter((s) => s.status === 'pending').length;
  const warnCount = lint.filter((i) => i.severity !== 'info').length;

  const openElement = (id: string) => {
    const e = model?.elements.find((x) => x.id === id);
    if (!e) return;
    if (e.kind === 'system') navigate(`containers:${id}`);
    else if (e.kind === 'container') navigate(`components:${id}`);
  };

  const downloadSvg = () => {
    const svg = canvas.current?.exportSvg();
    if (!svg) return;
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
    a.download = `${viewKey.replace(':', '-')}.svg`;
    a.click();
  };

  const copyMermaid = async () => {
    const text = await api.exportText('mermaid', viewKey);
    await navigator.clipboard.writeText(text).catch(() => {});
    flash('Mermaid C4 copied to the clipboard');
  };

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <svg width="22" height="22" viewBox="0 0 32 32">
            <circle cx="16" cy="16" r="10" fill="none" stroke="#a78bfa" strokeWidth="2.6" />
            <circle cx="16" cy="16" r="4" fill="#60a5fa" />
          </svg>
          <span>speculos</span>
        </div>
        <div className="model-name" title={file}>
          {model?.name ?? '…'}
        </div>
        <nav className="crumbs">
          {view?.breadcrumbs.map((c, i) => (
            <span key={c.view}>
              {i > 0 && <span className="sep">›</span>}
              <a className={c.view === viewKey ? 'current' : ''} onClick={() => navigate(c.view)}>
                {c.label}
              </a>
            </span>
          ))}
        </nav>
        <div className="spacer" />
        <div className="seg-control" title="Lifecycle lens">
          {(['current', 'all', 'target'] as Lens[]).map((l) => (
            <button key={l} className={lens === l ? 'on' : ''} onClick={() => setLens(l)}>
              {l === 'current' ? 'As-is' : l === 'target' ? 'To-be' : 'All'}
            </button>
          ))}
        </div>
        <div className="seg-control" title="Colour by">
          {(['level', 'team', 'status'] as ColorBy[]).map((c) => (
            <button key={c} className={colorBy === c ? 'on' : ''} onClick={() => setColorBy(c)}>
              {c}
            </button>
          ))}
        </div>
        <button className="icon-btn" disabled={!undoable.undo} title="Undo (⌘Z)" onClick={() => api.undo()}>↶</button>
        <button className="icon-btn" disabled={!undoable.redo} title="Redo (⇧⌘Z)" onClick={() => api.redo()}>↷</button>
        <button className="icon-btn" title="Download SVG" onClick={downloadSvg}>⤓</button>
        <button className="icon-btn" title="Copy as Mermaid C4" onClick={copyMermaid}>M</button>
        <span className={`conn ${connected ? 'up' : 'down'}`} title={connected ? 'Live' : 'Disconnected'} />
      </header>

      <aside className="left">
        <div className="section-title">Views</div>
        <div className="views">
          {views.map((v) => (
            <a key={v.view} className={`view-link${v.view === viewKey ? ' active' : ''}`} style={{ paddingLeft: 12 + v.depth * 14 }} onClick={() => navigate(v.view)}>
              <Icon name={v.view === 'landscape' ? 'system' : v.view.startsWith('context') ? 'topic' : v.view.startsWith('containers') ? 'service' : 'component'} size={13} color="#7c8aa5" />
              {v.title}
            </a>
          ))}
        </div>
        {model && model.flows.length > 0 && (
          <>
            <div className="section-title">Flows</div>
            <div className="views">
              {model.flows.map((f) => (
                <a
                  key={f.id}
                  className={`view-link${flowId === f.id ? ' active' : ''}`}
                  onClick={() => {
                    setFlowId(flowId === f.id ? '' : f.id);
                    setFlowStep(flowId === f.id ? 0 : 1);
                  }}
                >
                  <Icon name="queue" size={13} color="#fbbf24" />
                  {f.name}
                </a>
              ))}
            </div>
          </>
        )}
        <div className="section-title">Model</div>
        {model && <Outline model={model} selected={selected} colorBy={colorBy} onSelect={(id) => (setSelected(id), setTab('inspect'))} onOpen={openElement} />}
      </aside>

      <main className="stage">
        <Canvas ref={canvas} layout={layout} layoutKey={view?.key} viewKey={viewKey} colorBy={colorBy} selected={selected} flow={view?.flow} flowStep={flowStep} onSelect={setSelected} onZoom={navigate} />
        {view && (
          <div className="view-title">
            <h1>{view.title}</h1>
            <p>{view.subtitle}{lens !== 'all' ? ` · ${lens === 'current' ? 'as-is' : 'to-be'}` : ''}</p>
          </div>
        )}
        {viewError && <div className="view-error">{viewError}</div>}
        {model && model.elements.length === 0 && (
          <div className="empty-state">
            <h2>An empty architecture</h2>
            <p>Add a system on the right, ask your coding agent to <code>/speculos</code> the codebase, or join the voice session and start talking.</p>
          </div>
        )}
        {flow && (
          <div className="flow-bar">
            <div className="flow-name">
              <Icon name="queue" size={14} color="#fbbf24" /> {flow.name}
            </div>
            <button className="icon-btn" onClick={() => setFlowStep((s) => Math.max(1, s - 1))}>‹</button>
            <div className="flow-step">
              <b>{flowStep}</b>/{flow.steps.length} {flow.steps[flowStep - 1]?.label ?? ''}
              {view?.flow && flowStep > 0 && !view.flow[flowStep - 1]?.edge && <span className="muted"> (not visible in this view)</span>}
            </div>
            <button className="icon-btn" onClick={() => setFlowStep((s) => Math.min(flow.steps.length, s + 1))}>›</button>
            <button className="icon-btn" onClick={() => (setFlowId(''), setFlowStep(0))}>×</button>
          </div>
        )}
        <div className="legend">
          {(['person', 'system', 'container', 'component'] as const).map((k) => (
            <span key={k}>
              <i style={{ background: LEVEL[k] }} />
              {k}
            </span>
          ))}
          <span>
            <i style={{ background: EXTERNAL }} />
            external
          </span>
          <span className="sep" />
          <span>
            <svg width="26" height="6"><line x1="0" y1="3" x2="26" y2="3" stroke="#8b9ab5" strokeWidth="1.6" /></svg>sync
          </span>
          <span>
            <svg width="26" height="6"><line x1="0" y1="3" x2="26" y2="3" stroke="#8b9ab5" strokeWidth="1.6" strokeDasharray="5 4" /></svg>async
          </span>
          <span>
            <svg width="26" height="6"><line x1="0" y1="3" x2="26" y2="3" stroke="#8b9ab5" strokeWidth="1.6" strokeDasharray="1.5 4" strokeLinecap="round" /></svg>data
          </span>
          <span>
            <i className="ring" style={{ borderColor: STATUS.proposed }} />
            proposed
          </span>
        </div>
        {toast && <div className="toast">{toast}</div>}
      </main>

      <aside className="right">
        <div className="tabs">
          <button className={tab === 'inspect' ? 'on' : ''} onClick={() => setTab('inspect')}>Inspect</button>
          <button className={tab === 'voice' ? 'on' : ''} onClick={() => setTab('voice')}>
            Voice{pendingCount > 0 && <span className="badge">{pendingCount}</span>}
          </button>
          <button className={tab === 'issues' ? 'on' : ''} onClick={() => setTab('issues')}>
            Issues{warnCount > 0 && <span className="badge warn">{warnCount}</span>}
          </button>
        </div>
        <div className="tab-body">
          {tab === 'inspect' && model && <Inspector model={model} id={selected} view={viewKey} onSelect={setSelected} onOpen={openElement} />}
          {tab === 'voice' && <VoicePanel settings={settings} transcript={transcript} suggestions={suggestions} />}
          {tab === 'issues' && <Issues issues={lint} onSelect={(id) => (setSelected(id), setTab('inspect'))} />}
        </div>
      </aside>
    </div>
  );
}
