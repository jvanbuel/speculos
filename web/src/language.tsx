// The ubiquitous language: a glossary per bounded context, editors for terms
// and contexts, and highlighting of the language in the live transcript.

import { Fragment, useEffect, useMemo, useState, type ReactNode } from 'react';
import { api } from './api';
import { Icon } from './icons';
import { SUBDOMAIN_LABEL, TERM_COLORS, TERM_LABEL, type Paint } from './theme';
import { CONTEXT_PATTERNS, TERM_KINDS, type BoundedContext, type Model, type SubdomainType, type Term, type TermKind } from './types';

const report = (e: unknown) => alert(e instanceof Error ? e.message : String(e));
const list = (s: string) =>
  s
    .split(',')
    .map((x) => x.trim())
    .filter(Boolean);

function TextField({ label, value, onCommit, multiline, placeholder }: { label: string; value?: string; onCommit: (v: string) => void; multiline?: boolean; placeholder?: string }) {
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

/* --------------------------------------------------------------- glossary */

export function LanguagePanel({
  model,
  paint,
  view,
  selected,
  onSelect,
  onNavigate,
}: {
  model: Model;
  paint: Paint;
  view: string;
  selected: string | null;
  onSelect: (id: string) => void;
  onNavigate: (view: string) => void;
}) {
  const contexts = model.contexts ?? [];
  const terms = model.terms ?? [];
  const inView = view.startsWith('domain:') ? view.slice(7) : '';
  const [ctx, setCtx] = useState<string>(inView);
  const [q, setQ] = useState('');
  useEffect(() => setCtx(inView), [inView]);

  const shown = useMemo(() => {
    const needle = q.trim().toLowerCase();
    return terms
      .filter((t) => !ctx || t.context === ctx)
      .filter(
        (t) =>
          !needle ||
          t.name.toLowerCase().includes(needle) ||
          (t.definition ?? '').toLowerCase().includes(needle) ||
          (t.aliases ?? []).some((a) => a.toLowerCase().includes(needle)) ||
          (t.avoid ?? []).some((a) => a.toLowerCase().includes(needle)),
      )
      .sort((a, b) => a.name.localeCompare(b.name));
  }, [terms, ctx, q]);

  const groups: [BoundedContext | null, Term[]][] = [...contexts.map((c) => [c, shown.filter((t) => t.context === c.id)] as [BoundedContext, Term[]]), [null, shown.filter((t) => !t.context)]];
  const termName = (id: string) => terms.find((t) => t.id === id)?.name ?? id;

  return (
    <div className="language">
      <div className="lang-tools">
        <select value={ctx} onChange={(e) => setCtx(e.target.value)}>
          <option value="">All bounded contexts</option>
          {contexts.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
        <input placeholder="Search terms, synonyms, avoided words…" value={q} onChange={(e) => setQ(e.target.value)} />
      </div>
      <div className="lang-actions">
        <button className="btn small" onClick={() => onNavigate('contextmap')}>
          <Icon name="map" size={13} /> Context map
        </button>
        <a className="btn small" href="/api/export?format=owl" download title="The ubiquitous language as OWL (Turtle): one ontology per bounded context">
          <Icon name="language" size={13} /> OWL
        </a>
        <a className="btn small" href="/api/export?format=glossary" target="_blank" rel="noreferrer">
          Glossary
        </a>
      </div>

      {groups.map(([c, ts]) =>
        (c || ts.length > 0) && (!ctx || c?.id === ctx) ? (
          <div key={c?.id ?? '-'} className="lang-group">
            {c ? (
              <div className="lang-ctx" onClick={() => onSelect(c.id)}>
                <i style={{ background: paint.contexts.get(c.id) }} />
                <span className="lang-ctx-name">{c.name}</span>
                <span className={`sub ${c.type ?? 'supporting'}`}>{SUBDOMAIN_LABEL[c.type ?? 'supporting']}</span>
                <a
                  className="open"
                  title="Open this language as a diagram"
                  onClick={(e) => {
                    e.stopPropagation();
                    onNavigate(`domain:${c.id}`);
                  }}
                >
                  ⤢
                </a>
              </div>
            ) : (
              <div className="lang-ctx muted">Outside any bounded context</div>
            )}
            {ts.map((t) => (
              <div key={t.id} className={`term-row${selected === t.id ? ' active' : ''}`} onClick={() => onSelect(t.id)}>
                <div className="term-line">
                  <span className="term-dot" style={{ background: TERM_COLORS[t.kind ?? 'concept'] }} title={TERM_LABEL[t.kind ?? 'concept']} />
                  <b>{t.name}</b>
                  {(t.aliases ?? []).length > 0 && <span className="muted small"> · {t.aliases!.join(', ')}</span>}
                </div>
                {t.definition ? <div className="term-def">{t.definition}</div> : <div className="term-def missing">No definition yet</div>}
                <div className="term-facts">
                  {(t.avoid ?? []).map((a) => (
                    <span key={a} className="avoid" title="Agreed not to use this word">
                      {a}
                    </span>
                  ))}
                  {t.aggregate && <span>part of {termName(t.aggregate)}</span>}
                  {t.isA && <span>a kind of {termName(t.isA)}</span>}
                  {(t.mapsTo ?? []).map((m) => (
                    <span key={m} className="translation">
                      ↔ {termName(m)}
                    </span>
                  ))}
                </div>
              </div>
            ))}
            {c && ts.length === 0 && !q && <div className="muted small lang-empty">No terms yet. Say “define … as …”.</div>}
          </div>
        ) : null,
      )}
      <DefineTerm model={model} context={ctx} onDefined={onSelect} />
      <AddContext />
    </div>
  );
}

function DefineTerm({ model, context, onDefined }: { model: Model; context: string; onDefined: (id: string) => void }) {
  const [name, setName] = useState('');
  const [ctx, setCtx] = useState(context);
  const [kind, setKind] = useState<TermKind>('concept');
  const [definition, setDefinition] = useState('');
  useEffect(() => setCtx(context), [context]);
  const submit = () =>
    name.trim() &&
    api
      .ops([{ op: 'define', name, context: ctx || undefined, kind, definition: definition || undefined }])
      .then((r) => {
        setName('');
        setDefinition('');
        const m = /term (\S+)/.exec(r.changes[0] ?? '');
        if (m) onDefined(m[1]);
      })
      .catch(report);
  return (
    <div className="define">
      <div className="section-title">Define a term</div>
      <input placeholder="Term, e.g. Invoice" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && submit()} />
      <div className="row2">
        <select value={ctx} onChange={(e) => setCtx(e.target.value)}>
          <option value="">No context</option>
          {(model.contexts ?? []).map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
        <select value={kind} onChange={(e) => setKind(e.target.value as TermKind)}>
          {TERM_KINDS.map((k) => (
            <option key={k} value={k}>
              {TERM_LABEL[k]}
            </option>
          ))}
        </select>
      </div>
      <textarea rows={2} placeholder="What it means, in the words of the domain experts" value={definition} onChange={(e) => setDefinition(e.target.value)} />
      <button className="btn" onClick={submit}>
        Define
      </button>
    </div>
  );
}

function AddContext() {
  const [name, setName] = useState('');
  const [type, setType] = useState<SubdomainType>('supporting');
  const submit = () =>
    name.trim() &&
    api
      .ops([{ op: 'context', name, type }])
      .then(() => setName(''))
      .catch(report);
  return (
    <div className="define">
      <div className="section-title">New bounded context</div>
      <div className="row2">
        <input placeholder="e.g. Billing" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && submit()} />
        <select value={type} onChange={(e) => setType(e.target.value as SubdomainType)}>
          <option value="core">core</option>
          <option value="supporting">supporting</option>
          <option value="generic">generic</option>
        </select>
      </div>
      <button className="btn" onClick={submit}>
        Add context
      </button>
    </div>
  );
}

/* -------------------------------------------------------------- inspectors */

export function TermInspector({ model, term, onSelect }: { model: Model; term: Term; onSelect: (id: string | null) => void }) {
  const t = term;
  const terms = model.terms ?? [];
  const define = (patch: Record<string, unknown>) => api.ops([{ op: 'define', id: t.id, name: t.name, ...patch }]).catch(report);
  const name = (id: string) => {
    const o = terms.find((x) => x.id === id);
    return o ? (o.context !== t.context ? `${o.name} (${model.contexts?.find((c) => c.id === o.context)?.name ?? o.context})` : o.name) : id;
  };
  const incoming = terms.flatMap((o) => (o.relations ?? []).filter((r) => r.to === t.id).map((r) => ({ from: o, r })));
  const [verb, setVerb] = useState('');
  const [to, setTo] = useState('');
  const [card, setCard] = useState('');
  const ctxName = model.contexts?.find((c) => c.id === t.context)?.name;
  return (
    <div className="inspector">
      <div className="insp-head">
        <span className="term-dot big" style={{ background: TERM_COLORS[t.kind ?? 'concept'] }} />
        <div>
          <div className="insp-kind">
            {TERM_LABEL[t.kind ?? 'concept']}
            {ctxName ? ` in ${ctxName}` : ''}
          </div>
          <div className="insp-id">#{t.id}</div>
        </div>
      </div>
      <TextField label="Term" value={t.name} onCommit={(v) => api.ops([{ op: 'define', id: t.id, name: v }]).catch(report)} />
      <label className="field">
        <span>Kind</span>
        <select value={t.kind ?? 'concept'} onChange={(e) => define({ kind: e.target.value })}>
          {TERM_KINDS.map((k) => (
            <option key={k} value={k}>
              {TERM_LABEL[k]}
            </option>
          ))}
        </select>
      </label>
      <TextField label="Definition" value={t.definition} multiline placeholder="What the domain experts mean by it" onCommit={(v) => define({ definition: v })} />
      <div className="chips">
        <span className="chips-label">Also called</span>
        {(t.aliases ?? []).map((a) => (
          <span key={a} className="chip">
            {a}
          </span>
        ))}
        <AddWord placeholder="synonym" onAdd={(w) => define({ aliases: [w] })} />
      </div>
      <div className="chips">
        <span className="chips-label">Don’t say</span>
        {(t.avoid ?? []).map((a) => (
          <span key={a} className="chip avoid">
            {a}
          </span>
        ))}
        <AddWord placeholder="word to avoid" onAdd={(w) => define({ avoid: [w] })} />
      </div>
      <div className="row2">
        <label className="field">
          <span>Aggregate</span>
          <select value={t.aggregate ?? ''} onChange={(e) => define({ aggregate: e.target.value })}>
            <option value="">—</option>
            {terms
              .filter((o) => o.id !== t.id && o.context === t.context && o.kind === 'aggregate')
              .map((o) => (
                <option key={o.id} value={o.id}>
                  {o.name}
                </option>
              ))}
          </select>
        </label>
        <label className="field">
          <span>A kind of</span>
          <select value={t.isA ?? ''} onChange={(e) => define({ isA: e.target.value })}>
            <option value="">—</option>
            {terms
              .filter((o) => o.id !== t.id)
              .map((o) => (
                <option key={o.id} value={o.id}>
                  {name(o.id)}
                </option>
              ))}
          </select>
        </label>
      </div>
      <div className="section-title">Relations</div>
      <div className="rels">
        {(t.relations ?? []).map((r, i) => (
          <div key={i} className="rel term-rel">
            <span className="muted">{r.verb}</span>
            {r.cardinality && <span className="card">{r.cardinality}</span>}
            <a onClick={() => onSelect(r.to)}>{name(r.to)}</a>
            <button className="x" title="Remove" onClick={() => api.ops([{ op: 'unrelateTerms', from: t.id, to: r.to, verb: r.verb }]).catch(report)}>
              ×
            </button>
          </div>
        ))}
        {incoming.map(({ from, r }, i) => (
          <div key={`in${i}`} className="rel">
            <span className="arrow">←</span>
            <a onClick={() => onSelect(from.id)}>{name(from.id)}</a>
            <span className="muted">{r.verb}</span>
          </div>
        ))}
        {(t.mapsTo ?? []).map((m) => (
          <div key={m} className="rel">
            <span className="arrow translation">↔</span>
            <a onClick={() => onSelect(m)}>{name(m)}</a>
            <span className="muted">translation</span>
          </div>
        ))}
      </div>
      <div className="add-rel">
        <div className="row3">
          <input placeholder="verb, e.g. contains" value={verb} onChange={(e) => setVerb(e.target.value)} />
          <input placeholder="1..*" value={card} onChange={(e) => setCard(e.target.value)} />
        </div>
        <select value={to} onChange={(e) => setTo(e.target.value)}>
          <option value="">…which term?</option>
          {terms
            .filter((o) => o.id !== t.id)
            .map((o) => (
              <option key={o.id} value={o.id}>
                {name(o.id)}
              </option>
            ))}
        </select>
        {to && verb && (
          <button
            className="btn"
            onClick={() =>
              api
                .ops([{ op: 'relateTerms', from: t.id, verb, to, cardinality: card || undefined }])
                .then(() => (setVerb(''), setTo(''), setCard('')))
                .catch(report)
            }
          >
            Relate
          </button>
        )}
        <select value="" onChange={(e) => e.target.value && define({ mapsTo: [e.target.value] })}>
          <option value="">Translates to a term in another context…</option>
          {terms
            .filter((o) => o.context !== t.context)
            .map((o) => (
              <option key={o.id} value={o.id}>
                {name(o.id)}
              </option>
            ))}
        </select>
      </div>
      {(t.implementedBy ?? []).length > 0 && (
        <>
          <div className="section-title">Implemented by</div>
          <div className="rels">
            {t.implementedBy!.map((e) => (
              <div key={e} className="rel">
                <a onClick={() => onSelect(e)}>{model.elements.find((x) => x.id === e)?.name ?? e}</a>
              </div>
            ))}
          </div>
        </>
      )}
      <button className="btn danger" onClick={() => confirm(`Remove the term ${t.name}?`) && api.ops([{ op: 'undefine', target: t.id }]).then(() => onSelect(null)).catch(report)}>
        Remove term
      </button>
    </div>
  );
}

function AddWord({ placeholder, onAdd }: { placeholder: string; onAdd: (w: string) => void }) {
  const [v, setV] = useState('');
  return (
    <input
      className="chip-input"
      placeholder={`+ ${placeholder}`}
      value={v}
      onChange={(e) => setV(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && v.trim()) {
          list(v).forEach(onAdd);
          setV('');
        }
      }}
    />
  );
}

export function ContextInspector({ model, context, paint, onSelect, onNavigate }: { model: Model; context: BoundedContext; paint: Paint; onSelect: (id: string | null) => void; onNavigate: (v: string) => void }) {
  const c = context;
  const set = (patch: Record<string, unknown>) => api.ops([{ op: 'context', id: c.id, name: c.name, ...patch }]).catch(report);
  const rels = (model.context_map ?? []).filter((r) => r.upstream === c.id || r.downstream === c.id);
  const cname = (id: string) => model.contexts?.find((x) => x.id === id)?.name ?? id;
  const elements = model.elements.filter((e) => paint.elementContext.get(e.id) === c.id && e.context === c.id);
  const others = (model.contexts ?? []).filter((x) => x.id !== c.id);
  const [other, setOther] = useState('');
  const [pattern, setPattern] = useState('');
  const [upstream, setUpstream] = useState(true);
  const count = (model.terms ?? []).filter((t) => t.context === c.id).length;
  return (
    <div className="inspector">
      <div className="insp-head">
        <Icon name="context" size={18} color={paint.contexts.get(c.id)} />
        <div>
          <div className="insp-kind">bounded context · {SUBDOMAIN_LABEL[c.type ?? 'supporting']}</div>
          <div className="insp-id">#{c.id}</div>
        </div>
        <button className="btn small" onClick={() => onNavigate(`domain:${c.id}`)}>
          Language ⤢
        </button>
      </div>
      <TextField label="Name" value={c.name} onCommit={(v) => api.ops([{ op: 'context', id: c.id, name: v }]).catch(report)} />
      <div className="row2">
        <label className="field">
          <span>Subdomain</span>
          <select value={c.type ?? 'supporting'} onChange={(e) => set({ type: e.target.value })}>
            <option value="core">core</option>
            <option value="supporting">supporting</option>
            <option value="generic">generic</option>
          </select>
        </label>
        <TextField label="Team" value={c.team} onCommit={(v) => set({ team: v })} />
      </div>
      <TextField label="Description" value={c.description} multiline onCommit={(v) => set({ description: v })} />
      <div className="muted small">{count} terms in its language</div>
      <div className="section-title">Context map</div>
      <div className="rels">
        {rels.map((r) => (
          <div key={`${r.upstream}-${r.downstream}`} className="rel">
            <span className="arrow">{r.upstream === c.id ? 'U →' : '← D'}</span>
            <a onClick={() => onSelect(r.upstream === c.id ? r.downstream : r.upstream)}>{cname(r.upstream === c.id ? r.downstream : r.upstream)}</a>
            <span className="muted">{r.patterns.join(', ')}</span>
            <button className="x" title="Remove" onClick={() => api.ops([{ op: 'unmapContexts', upstream: r.upstream, downstream: r.downstream }]).catch(report)}>
              ×
            </button>
          </div>
        ))}
        {rels.length === 0 && <div className="muted small">Not on the context map yet.</div>}
      </div>
      {others.length > 0 && (
        <div className="add-rel">
          <div className="row2">
            <select value={upstream ? 'u' : 'd'} onChange={(e) => setUpstream(e.target.value === 'u')}>
              <option value="u">upstream of</option>
              <option value="d">downstream of</option>
            </select>
            <select value={other} onChange={(e) => setOther(e.target.value)}>
              <option value="">context…</option>
              {others.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.name}
                </option>
              ))}
            </select>
          </div>
          <select value={pattern} onChange={(e) => setPattern(e.target.value)}>
            <option value="">pattern (optional)</option>
            {CONTEXT_PATTERNS.map((p) => (
              <option key={p}>{p}</option>
            ))}
          </select>
          {other && (
            <button
              className="btn"
              onClick={() =>
                api
                  .ops([{ op: 'mapContexts', upstream: upstream ? c.id : other, downstream: upstream ? other : c.id, patterns: pattern ? [pattern] : [] }])
                  .then(() => (setOther(''), setPattern('')))
                  .catch(report)
              }
            >
              Map
            </button>
          )}
        </div>
      )}
      {elements.length > 0 && (
        <>
          <div className="section-title">Implemented by</div>
          <div className="rels">
            {elements.map((e) => (
              <div key={e.id} className="rel">
                <a onClick={() => onSelect(e.id)}>{e.name}</a>
                <span className="muted">{e.kind}</span>
              </div>
            ))}
          </div>
        </>
      )}
      <button className="btn danger" onClick={() => confirm(`Remove ${c.name} with its ${count} terms?`) && api.ops([{ op: 'removeContext', target: c.id }]).then(() => onSelect(null)).catch(report)}>
        Remove bounded context
      </button>
    </div>
  );
}

/* ------------------------------------------------------- transcript markup */

interface Lexeme {
  re: RegExp;
  term: Term;
  avoid: boolean;
}

export function lexicon(model: Model | null): Lexeme[] {
  const out: Lexeme[] = [];
  const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  for (const t of model?.terms ?? []) {
    for (const w of [t.name, ...(t.aliases ?? [])]) out.push({ re: new RegExp(`\\b${esc(w)}(?:e?s)?\\b`, 'i'), term: t, avoid: false });
    for (const w of t.avoid ?? []) out.push({ re: new RegExp(`\\b${esc(w)}(?:e?s)?\\b`, 'i'), term: t, avoid: true });
  }
  // longest words first, so "order line" wins over "order"
  return out.sort((a, b) => b.re.source.length - a.re.source.length);
}

/** Mark the words of the ubiquitous language in a sentence; avoided words in red. */
export function highlight(text: string, lex: Lexeme[]): ReactNode {
  if (!lex.length) return text;
  let best: { i: number; len: number; l: Lexeme } | null = null;
  for (const l of lex) {
    const m = l.re.exec(text);
    if (m && (!best || m.index < best.i || (m.index === best.i && m[0].length > best.len))) best = { i: m.index, len: m[0].length, l };
  }
  if (!best) return text;
  const word = text.slice(best.i, best.i + best.len);
  const t = best.l.term;
  const title = best.l.avoid ? `Avoid “${word}”: say “${t.name}”` : `${t.name} (${TERM_LABEL[t.kind ?? 'concept']})${t.definition ? `: ${t.definition}` : ''}`;
  return (
    <Fragment>
      {text.slice(0, best.i)}
      <span className={best.l.avoid ? 'lex avoid' : 'lex'} title={title} style={best.l.avoid ? undefined : { borderColor: TERM_COLORS[t.kind ?? 'concept'] }}>
        {word}
      </span>
      {highlight(text.slice(best.i + best.len), lex)}
    </Fragment>
  );
}
