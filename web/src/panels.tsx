import { useEffect, useMemo, useRef, useState } from 'react';
import { api, report } from './api';
import { Icon } from './icons';
import { LOGO_NAMES, LogoMark, logoFor } from './logos';
import { ContextInspector, highlight, lexicon, TermInspector } from './language';
import { accent, speakerColor, type Paint } from './theme';
import { ARCHETYPES, archetypeOf, type Element, type Issue, type Kind, type Model, type Segment, type Settings, type Status, type Suggestion } from './types';
import { startVoice, type VoiceMode, type VoiceSession } from './voice';


/* ---------------------------------------------------------------- outline */

/** A sidebar section that folds away and remembers it. */
export function Section({ id, title, count, defaultOpen = true, children }: { id: string; title: string; count?: number; defaultOpen?: boolean; children: React.ReactNode }) {
  const key = `speculos.section.${id}`;
  const [open, setOpen] = useState(() => (localStorage.getItem(key) ?? (defaultOpen ? '1' : '0')) === '1');
  useEffect(() => localStorage.setItem(key, open ? '1' : '0'), [key, open]);
  return (
    <>
      <div
        className="section-title fold"
        role="button"
        tabIndex={0}
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        onKeyDown={(e) => (e.key === 'Enter' || e.key === ' ') && (e.preventDefault(), setOpen((o) => !o))}
      >
        <span className="twisty">{open ? '▾' : '▸'}</span>
        {title}
        {count !== undefined && <span className="count">{count}</span>}
      </div>
      {open && children}
    </>
  );
}

/** The views an element opens: its context and containers, or its components. */
function elementViews(e: Element, hasKids: boolean): { view: string; icon: string; title: string }[] {
  if (e.kind === 'system' && !e.external) {
    const out = [{ view: `context:${e.id}`, icon: 'topic', title: 'Context view' }];
    if (hasKids) out.push({ view: `containers:${e.id}`, icon: 'service', title: 'Containers view' });
    return out;
  }
  if (e.kind === 'container' && hasKids) return [{ view: `components:${e.id}`, icon: 'component', title: 'Components view' }];
  return [];
}

/** Which top-level elements a tree shows. */
export type OutlineGroup = 'own' | 'people' | 'external';
export const inGroup = (e: Element, g: OutlineGroup) => (g === 'people' ? e.kind === 'person' : e.kind !== 'person' && (g === 'external') === !!e.external);

export function Outline({
  group,
  model,
  selected,
  viewKey,
  paint,
  onSelect,
  onOpen,
  onNavigate,
  changes,
}: {
  group: OutlineGroup;
  model: Model;
  selected: string | null;
  viewKey: string;
  paint: Paint;
  onSelect: (id: string) => void;
  onOpen: (id: string) => void;
  onNavigate: (view: string) => void;
  /** Uncommitted changes per element id, coloured like an editor's git status. */
  changes?: Record<string, 'added' | 'changed' | 'inside'>;
}) {
  // Folded by default; the path to the selection and to the open view unfolds.
  const [unfolded, setUnfolded] = useState<Record<string, boolean>>({});
  const byId = useMemo(() => new Map(model.elements.map((e) => [e.id, e])), [model]);
  const children = (p?: string) => model.elements.filter((e) => (e.parent ?? undefined) === p);
  const onPath = useMemo(() => {
    const s = new Set<string>();
    const climb = (id?: string) => {
      for (let e = id ? byId.get(id) : undefined; e?.parent; e = byId.get(e.parent)) s.add(e.parent);
    };
    climb(selected ?? undefined);
    const subject = viewKey.split(':')[1];
    if (subject && byId.has(subject)) (s.add(subject), climb(subject));
    return s;
  }, [selected, viewKey, byId]);

  const row = (e: Element, depth: number): React.ReactNode => {
    const kids = children(e.id);
    const open = unfolded[e.id] ?? onPath.has(e.id);
    const views = elementViews(e, kids.length > 0);
    const current = views.some((v) => v.view === viewKey);
    return (
      <div key={e.id}>
        <div
          className={`tree-row${selected === e.id ? ' active' : ''}${current ? ' current' : ''}`}
          style={{ paddingLeft: 10 + depth * 14 }}
          onClick={() => onSelect(e.id)}
          onDoubleClick={() => onOpen(e.id)}
          tabIndex={0}
          role="treeitem"
          aria-selected={selected === e.id}
          aria-expanded={kids.length ? open : undefined}
          onKeyDown={(ev) => {
            if (ev.target !== ev.currentTarget) return;
            if (ev.key === 'Enter') ev.shiftKey ? onOpen(e.id) : onSelect(e.id);
            else if (ev.key === 'ArrowRight' && kids.length) setUnfolded((u) => ({ ...u, [e.id]: true }));
            else if (ev.key === 'ArrowLeft' && kids.length) setUnfolded((u) => ({ ...u, [e.id]: false }));
            else return;
            ev.preventDefault();
          }}
        >
          <span className="twisty" onClick={(ev) => (ev.stopPropagation(), setUnfolded((u) => ({ ...u, [e.id]: !open })))}>
            {kids.length ? (open ? '▾' : '▸') : ''}
          </span>
          <Icon name={archetypeOf(e)} size={14} color={accent(e, paint)} />
          <span className={`tree-name${e.status === 'deprecated' ? ' strike' : ''}${changes?.[e.id] ? ` git-${changes[e.id]}` : ''}`}>{e.name}</span>
          {e.status && e.status !== 'existing' && <span className={`dot ${e.status}`} title={e.status} />}
          {views.length > 0 && (
            <span className="tree-views">
              {views.map((v) => (
                <button key={v.view} className={v.view === viewKey ? 'on' : ''} title={v.title} aria-label={v.title} onClick={(ev) => (ev.stopPropagation(), onNavigate(v.view))}>
                  <Icon name={v.icon} size={12} color="currentColor" />
                </button>
              ))}
            </span>
          )}
          {changes?.[e.id] && (
            <span className={`git-mark git-${changes[e.id]}`} title={changes[e.id] === 'inside' ? 'changes inside' : `uncommitted: ${changes[e.id]}`}>
              {changes[e.id] === 'added' ? 'A' : changes[e.id] === 'changed' ? 'M' : '•'}
            </span>
          )}
        </div>
        {open && kids.map((k) => row(k, depth + 1))}
      </div>
    );
  };

  return <div className="tree">{children(undefined).filter((e) => inGroup(e, group)).map((e) => row(e, 0))}</div>;
}

/* -------------------------------------------------------------- inspector */

function Field({ label, value, onCommit, multiline, placeholder }: { label: string; value?: string; onCommit: (v: string) => void; multiline?: boolean; placeholder?: string }) {
  const [v, setV] = useState(value ?? '');
  useEffect(() => setV(value ?? ''), [value]);
  const commit = () => v !== (value ?? '') && onCommit(v);
  return (
    <label className="field">
      <span>{label}</span>
      {multiline ? (
        <textarea value={v} placeholder={placeholder} rows={3} onChange={(e) => setV(e.target.value)} onBlur={commit} />
      ) : (
        <input value={v} placeholder={placeholder} onChange={(e) => setV(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()} />
      )}
    </label>
  );
}

/** Logo: a technology name (with suggestions from the bundled brands) or an image URL. */
function LogoField({ e, onCommit }: { e: Element; onCommit: (v: string) => void }) {
  const [v, setV] = useState(e.icon ?? '');
  useEffect(() => setV(e.icon ?? ''), [e.icon]);
  const logo = logoFor({ ...e, icon: v });
  const auto = !v.trim() && logo?.kind === 'icon' ? logo.slug : null;
  const commit = () => v !== (e.icon ?? '') && onCommit(v);
  return (
    <label className="field">
      <span>Logo</span>
      <div className="logo-field">
        <svg width={20} height={20} viewBox="0 0 20 20" aria-hidden>
          {logo && <LogoMark logo={logo} x={2} y={2} size={16} color="currentColor" />}
        </svg>
        <input
          value={v}
          list="logo-names"
          placeholder={auto ? `${auto} (from technology)` : 'python, postgresql, or an image URL'}
          onChange={(ev) => setV(ev.target.value)}
          onBlur={commit}
          onKeyDown={(ev) => ev.key === 'Enter' && (ev.target as HTMLInputElement).blur()}
        />
      </div>
      {v.trim() && !logo && <span className="field-hint">No logo called “{v.trim()}”. Use a name from the list or an image URL.</span>}
      <datalist id="logo-names">
        {LOGO_NAMES.map((n) => (
          <option key={n} value={n} />
        ))}
      </datalist>
    </label>
  );
}

export function Inspector({
  model,
  id,
  view,
  paint,
  onSelect,
  onOpen,
  onNavigate,
}: {
  model: Model;
  id: string | null;
  view: string;
  paint: Paint;
  onSelect: (id: string | null) => void;
  onOpen: (id: string) => void;
  onNavigate: (view: string) => void;
}) {
  // nodes of grouped views and aggregate boundaries carry prefixed ids
  const real = id?.startsWith('agg:') ? id.slice(4) : id?.startsWith('ctx:') ? id.split(':').pop()! : id;
  const term = real ? model.terms?.find((t) => t.id === real) : undefined;
  if (term) return <TermInspector key={term.id} model={model} term={term} onSelect={onSelect} />;
  const context = real ? model.contexts?.find((c) => c.id === real) : undefined;
  if (context) return <ContextInspector key={context.id} model={model} context={context} paint={paint} onSelect={onSelect} onNavigate={onNavigate} />;
  const e = real ? model.elements.find((x) => x.id === real) : undefined;
  if (!e) return <AddElement model={model} view={view} onAdded={onSelect} />;
  const update = (set: Record<string, unknown>) => api.ops([{ op: 'update', target: e.id, set }]).catch(report);
  const name = (x: string) => model.elements.find((el) => el.id === x)?.name ?? x;
  const out = model.relationships.filter((r) => r.from === e.id);
  const inc = model.relationships.filter((r) => r.to === e.id);
  const kids = model.elements.filter((x) => x.parent === e.id);
  return (
    <div className="inspector">
      <div className="insp-head">
        <Icon name={archetypeOf(e)} size={18} color={accent(e, { ...paint, by: 'level' })} />
        <div>
          <div className="insp-kind">{e.kind}{e.parent ? ` in ${name(e.parent)}` : ''}</div>
          <div className="insp-id">#{e.id}</div>
        </div>
        {kids.length > 0 && (
          <button className="btn small" onClick={() => onOpen(e.id)}>
            Open ⤢
          </button>
        )}
      </div>
      <Field label="Name" value={e.name} onCommit={(v) => update({ name: v })} />
      <div className="row2">
        <label className="field">
          <span>Type</span>
          <select value={archetypeOf(e)} onChange={(ev) => update({ type: ev.target.value })}>
            {ARCHETYPES[e.kind].map((a) => (
              <option key={a}>{a}</option>
            ))}
          </select>
        </label>
        <label className="field">
          <span>Status</span>
          <select value={e.status ?? 'existing'} onChange={(ev) => update({ status: ev.target.value as Status })}>
            {['existing', 'proposed', 'deprecated', 'removed'].map((s) => (
              <option key={s}>{s}</option>
            ))}
          </select>
        </label>
      </div>
      <Field label="Technology" value={e.technology} placeholder="e.g. Rust, axum" onCommit={(v) => update({ technology: v })} />
      {e.kind !== 'person' && <LogoField e={e} onCommit={(v) => update({ icon: v })} />}
      <Field label="Description" value={e.description} multiline onCommit={(v) => update({ description: v })} />
      {(model.contexts ?? []).length > 0 && e.kind !== 'person' && (
        <label className="field">
          <span>Bounded context</span>
          <select value={e.context ?? ''} onChange={(ev) => update({ context: ev.target.value })}>
            <option value="">{paint.elementContext.get(e.id) && !e.context ? `inherited: ${model.contexts!.find((c) => c.id === paint.elementContext.get(e.id))?.name}` : '—'}</option>
            {model.contexts!.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
      )}
      <div className="row2">
        <Field label="Team" value={e.team} onCommit={(v) => update({ team: v })} />
        {e.kind === 'system' && (
          <label className="field check">
            <input type="checkbox" checked={!!e.external} onChange={(ev) => update({ external: ev.target.checked })} /> External
          </label>
        )}
      </div>
      <div className="section-title">Relationships</div>
      <div className="rels">
        {out.map((r) => (
          <div key={r.id} className="rel">
            <span className="arrow">{r.interaction === 'async' ? '⇢' : '→'}</span>
            <a onClick={() => onSelect(r.to)}>{name(r.to)}</a>
            <span className="muted">{r.label}</span>
            <button className="x" title="Remove" aria-label="Remove" onClick={() => api.ops([{ op: 'unrelate', id: r.id }]).catch(report)}>×</button>
          </div>
        ))}
        {inc.map((r) => (
          <div key={r.id} className="rel">
            <span className="arrow">←</span>
            <a onClick={() => onSelect(r.from)}>{name(r.from)}</a>
            <span className="muted">{r.label}</span>
            <button className="x" title="Remove" aria-label="Remove" onClick={() => api.ops([{ op: 'unrelate', id: r.id }]).catch(report)}>×</button>
          </div>
        ))}
        {out.length + inc.length === 0 && <div className="muted small">Not connected yet.</div>}
      </div>
      <AddRelationship model={model} from={e} />
      <button className="btn danger" onClick={() => confirm(`Remove ${e.name}${kids.length ? ' and everything inside it' : ''}?`) && api.ops([{ op: 'remove', target: e.id }]).then(() => onSelect(null)).catch(report)}>
        Remove {e.kind}
      </button>
    </div>
  );
}

function AddRelationship({ model, from }: { model: Model; from: Element }) {
  const [to, setTo] = useState('');
  const [label, setLabel] = useState('');
  const [tech, setTech] = useState('');
  const [interaction, setInteraction] = useState('sync');
  const submit = () =>
    to &&
    api
      .ops([{ op: 'relate', from: from.id, to, label: label || undefined, technology: tech || undefined, interaction }])
      .then(() => (setTo(''), setLabel(''), setTech('')))
      .catch(report);
  return (
    <div className="add-rel">
      <select value={to} onChange={(e) => setTo(e.target.value)}>
        <option value="">Connect to…</option>
        {model.elements.filter((x) => x.id !== from.id).map((x) => (
          <option key={x.id} value={x.id}>
            {x.name} ({x.kind})
          </option>
        ))}
      </select>
      {to && (
        <>
          <input placeholder="Label, e.g. Places orders" value={label} onChange={(e) => setLabel(e.target.value)} />
          <div className="row2">
            <input placeholder="Technology" value={tech} onChange={(e) => setTech(e.target.value)} />
            <select value={interaction} onChange={(e) => setInteraction(e.target.value)}>
              <option value="sync">sync</option>
              <option value="async">async</option>
              <option value="data">data</option>
            </select>
          </div>
          <button className="btn" onClick={submit}>Add relationship</button>
        </>
      )}
    </div>
  );
}

function AddElement({ model, view, onAdded }: { model: Model; view: string; onAdded: (id: string) => void }) {
  const [focusKind, focus] = view.includes(':') ? view.split(':') : ['landscape', ''];
  const defaultKind: Kind = focusKind === 'containers' ? 'container' : focusKind === 'components' ? 'component' : 'system';
  const [kind, setKind] = useState<Kind>(defaultKind);
  const [name, setName] = useState('');
  const [parent, setParent] = useState('');
  useEffect(() => {
    setKind(defaultKind);
    setParent(focusKind === 'containers' || focusKind === 'components' ? focus : '');
  }, [view]); // eslint-disable-line react-hooks/exhaustive-deps
  const parents = model.elements.filter((e) => (kind === 'container' ? e.kind === 'system' : kind === 'component' ? e.kind === 'container' : false));
  const submit = () =>
    name.trim() &&
    api
      .ops([{ op: 'add', kind, name, in: parent || undefined }])
      .then((r) => {
        setName('');
        const m = /\(([^)]+)\)$/.exec(r.changes[0] ?? '');
        if (m) onAdded(m[1]);
      })
      .catch(report);
  return (
    <div className="inspector">
      <div className="empty-hint">
        Select an element to inspect it. Double-click to zoom in. Or add something:
      </div>
      <div className="row2">
        <select value={kind} onChange={(e) => setKind(e.target.value as Kind)}>
          {(['person', 'system', 'container', 'component'] as Kind[]).map((k) => (
            <option key={k}>{k}</option>
          ))}
        </select>
        {parents.length > 0 && (
          <select value={parent} onChange={(e) => setParent(e.target.value)}>
            <option value="">in…</option>
            {parents.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        )}
      </div>
      <input placeholder={`New ${kind} name`} value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && submit()} />
      <button className="btn" onClick={submit}>Add {kind}</button>
    </div>
  );
}

/* ----------------------------------------------------------------- issues */

export function Issues({ issues, onSelect }: { issues: Issue[]; onSelect: (id: string) => void }) {
  if (!issues.length) return <div className="empty-hint">No issues. The model is consistent.</div>;
  return (
    <div className="issues">
      {issues.map((i, n) => (
        <div key={n} className={`issue ${i.severity}`} onClick={() => i.target && onSelect(i.target)}>
          <span className="sev">{i.severity}</span>
          <span>{i.message}</span>
          <span className="rule">{i.rule}</span>
        </div>
      ))}
    </div>
  );
}

/* ------------------------------------------------------------------ voice */

export function VoicePanel({ model, settings, transcript, suggestions }: { model: Model | null; settings: Settings | null; transcript: Segment[]; suggestions: Suggestion[] }) {
  const lex = useMemo(() => lexicon(model), [model]);
  const [name, setName] = useState(() => localStorage.getItem('speculos.name') ?? '');
  const [mode, setMode] = useState<VoiceMode>('personal');
  const [status, setStatus] = useState<string>('idle');
  const [level, setLevel] = useState(0);
  const [text, setText] = useState('');
  const session = useRef<VoiceSession | null>(null);
  const logRef = useRef<HTMLDivElement>(null);

  useEffect(() => localStorage.setItem('speculos.name', name), [name]);
  useEffect(() => () => session.current?.stop(), []);
  useEffect(() => {
    logRef.current?.scrollTo({ top: logRef.current.scrollHeight, behavior: 'smooth' });
  }, [transcript.length]);

  const toggle = async () => {
    if (session.current) {
      session.current.stop();
      session.current = null;
      setStatus('idle');
      setLevel(0);
      return;
    }
    if (!settings) return;
    try {
      session.current = await startVoice(settings.voiceUrl, name || 'Guest', mode, {
        onLevel: setLevel,
        onStatus: (s, d) => setStatus(d ? `${s}: ${d}` : s),
      });
    } catch (e) {
      setStatus(`error: ${e instanceof Error ? e.message : e}`);
    }
  };

  const send = () => {
    if (!text.trim()) return;
    api.say(text, name || 'Keyboard').catch(report);
    setText('');
  };

  const pending = suggestions.filter((s) => s.status === 'pending' || s.status === 'failed');
  const recent = suggestions.filter((s) => s.status === 'applied' || s.status === 'rejected').slice(-4).reverse();
  const live = session.current && status === 'live';

  return (
    <div className="voice">
      <div className="voice-join">
        <input placeholder="Your name" value={name} onChange={(e) => setName(e.target.value)} disabled={!!session.current} />
        <select value={mode} onChange={(e) => setMode(e.target.value as VoiceMode)} disabled={!!session.current} title="Personal: this microphone is you. Room: one microphone, many voices, speakers are told apart automatically.">
          <option value="personal">My microphone</option>
          <option value="room">Room microphone</option>
        </select>
        <button className={`btn mic${live ? ' live' : ''}`} onClick={toggle}>
          <span className="meter" style={{ transform: `scaleY(${Math.min(1, level * 8)})` }} />
          {session.current ? 'Leave' : 'Join'}
        </button>
      </div>
      <div className="voice-status muted small">{status === 'idle' ? 'Voice is processed locally by the speculOS voice service.' : status}</div>

      {settings && (
        <div className="voice-settings">
          <label>
            Interpreter
            <select value={settings.interpreter} onChange={(e) => api.settings({ ...settings, interpreter: e.target.value as Settings['interpreter'] }).catch(report)}>
              <option value="off">off (agent reads transcript)</option>
              <option value="rules">rules (deterministic)</option>
              <option value="llm">local LLM</option>
              <option value="hybrid">rules + local LLM</option>
            </select>
          </label>
          <label className="check">
            <input type="checkbox" checked={settings.autoApply} onChange={(e) => api.settings({ ...settings, autoApply: e.target.checked }).catch(report)} />
            Auto-apply
          </label>
        </div>
      )}

      {pending.length > 0 && <div className="section-title">Suggestions</div>}
      <div className="suggestions">
        {pending.map((s) => (
          <div key={s.id} className={`suggestion ${s.status}`}>
            <div className="sg-head">
              <span className="speaker" style={{ color: speakerColor(s.speaker) }}>{s.speaker}</span>
              <span className="sg-src">{s.source}</span>
            </div>
            <div className="sg-quote">“{s.text}”</div>
            {s.summary.map((l, i) => (
              <div key={i} className="sg-op">{l}</div>
            ))}
            {s.error && <div className="sg-error">{s.error}</div>}
            <div className="sg-actions">
              <button className="btn small primary" onClick={() => api.decide(s.id, true).catch(report)}>Apply</button>
              <button className="btn small" onClick={() => api.decide(s.id, false).catch(report)}>Dismiss</button>
            </div>
          </div>
        ))}
        {recent.map((s) => (
          <div key={s.id} className={`suggestion done ${s.status}`}>
            <span className="sg-done">{s.status === 'applied' ? '✓' : '–'}</span> {s.summary.join(' · ')}
          </div>
        ))}
      </div>

      <div className="section-title">Transcript</div>
      <div className="transcript" ref={logRef}>
        {transcript.length === 0 && <div className="empty-hint">Join with a microphone, or type below. Try “add a queue called order events in speculos”.</div>}
        {transcript.map((s) => (
          <div key={s.id} className="seg">
            <span className="speaker" style={{ color: speakerColor(s.speaker) }}>{s.speaker}</span>
            <span>{highlight(s.text, lex)}</span>
          </div>
        ))}
      </div>
      <div className="say">
        <input placeholder="Say something (typed)…" value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && send()} />
        <button className="btn" onClick={send}>Send</button>
      </div>
    </div>
  );
}
