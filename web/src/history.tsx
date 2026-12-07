import { useEffect, useState } from 'react';
import { api, type Commit, type Diff, type DiffSection } from './api';
import type { Change, NodeChange } from './types';

const SECTIONS: [keyof Omit<Diff, 'model'>, string][] = [
  ['elements', 'Elements'],
  ['relationships', 'Relationships'],
  ['flows', 'Flows'],
  ['contexts', 'Bounded contexts'],
  ['contextMap', 'Context map'],
  ['terms', 'Terms'],
];

export function isEmptyDiff(d: Diff): boolean {
  return !d.model.length && SECTIONS.every(([k]) => !d[k].added.length && !d[k].removed.length && !d[k].changed.length);
}

/** Number of changed items in a diff. */
export function countDiff(d: Diff): number {
  return d.model.length + SECTIONS.reduce((n, [k]) => n + d[k].added.length + d[k].removed.length + d[k].changed.length, 0);
}

const CHANGE_LABEL: Record<Change, string> = { added: 'Added', removed: 'Removed', changed: 'Changed', inside: 'Changed inside' };

/** What changed about one node: its old and new values, field by field. */
export function NodeDiff({ name, c }: { name: string; c: NodeChange }) {
  return (
    <div className={`node-diff ${c.change}`}>
      <div className="node-diff-title">
        {CHANGE_LABEL[c.change]}: {name}
        {!!c.inside && <span className="muted"> · {c.inside} change{c.inside === 1 ? '' : 's'} inside</span>}
      </div>
      {c.fields?.map((f) => (
        <div key={f.field} className="node-diff-field">
          <span className="muted">{f.field}</span>
          {f.old && <del>{f.old}</del>}
          {f.new && <ins>{f.new}</ins>}
        </div>
      ))}
    </div>
  );
}

function Section({ title, s, onSelect }: { title: string; s: DiffSection; onSelect: (id: string) => void }) {
  if (!s.added.length && !s.removed.length && !s.changed.length) return null;
  return (
    <div className="diff-section">
      <div className="diff-title">{title}</div>
      {s.added.map((i) => (
        <div key={`a${i.id}`} className="diff-row added" onClick={() => onSelect(i.id)}>
          <b>+</b> {i.name}
        </div>
      ))}
      {s.changed.map((i) => (
        <div key={`c${i.id}`} className="diff-row changed" onClick={() => onSelect(i.id)}>
          <b>~</b> {i.name} <span className="muted">{i.fields?.join(', ')}</span>
        </div>
      ))}
      {s.removed.map((i) => (
        <div key={`r${i.id}`} className="diff-row removed">
          <b>−</b> {i.name}
        </div>
      ))}
    </div>
  );
}

export function DiffSummary({ diff, onSelect }: { diff: Diff; onSelect: (id: string) => void }) {
  if (isEmptyDiff(diff)) return <p className="muted">No changes to the model.</p>;
  return (
    <div className="diff">
      {diff.model.length > 0 && <div className="diff-row changed"><b>~</b> model <span className="muted">{diff.model.join(', ')}</span></div>}
      {SECTIONS.map(([k, title]) => (
        <Section key={k} title={title} s={diff[k]} onSelect={onSelect} />
      ))}
    </div>
  );
}

/** Git history of the model file. Picking a commit shows the model as it was then. */
export function HistoryPanel({ refresh, rev, diff, remote, onPick, onSelect }: {
  /** Changes whenever the history may have changed. */
  refresh: string;
  rev: string | null;
  diff: Diff | null;
  remote?: string | null;
  onPick: (rev: string | null) => void;
  onSelect: (id: string) => void;
}) {
  const [log, setLog] = useState<Commit[] | null>(null);
  const [pending, setPending] = useState<Diff | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.gitLog().then(setLog).catch((e) => setError(String(e.message ?? e)));
    api.gitDiff({ from: 'HEAD' }).then(setPending).catch(() => setPending(null));
  }, [refresh]);

  if (error) return <p className="empty-hint">{error}</p>;
  if (!log) return <p className="empty-hint">Loading history…</p>;
  if (!log.length) return <p className="empty-hint">The model file has no git history yet. Commit it to see its history here.</p>;

  return (
    <div className="history">
      {remote && <p className="muted small">Edits are committed and pushed to {remote}.</p>}
      <a className={`commit${rev === null ? ' on' : ''}`} onClick={() => onPick(null)}>
        <div className="subject">Live model</div>
        <div className="meta">{pending && !isEmptyDiff(pending) ? 'uncommitted changes' : 'same as the last commit'}</div>
      </a>
      {rev === null && pending && !isEmptyDiff(pending) && <DiffSummary diff={pending} onSelect={onSelect} />}
      {log.map((c) => (
        <div key={c.rev}>
          <a className={`commit${rev === c.rev ? ' on' : ''}`} onClick={() => onPick(c.rev)}>
            <div className="subject">{c.subject}</div>
            <div className="meta">
              <code>{c.short}</code> {c.author} · {new Date(c.date).toLocaleString()}
            </div>
          </a>
          {rev === c.rev && diff && <DiffSummary diff={diff} onSelect={onSelect} />}
        </div>
      ))}
    </div>
  );
}
