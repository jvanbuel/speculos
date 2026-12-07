import { Command } from 'cmdk';
import { useEffect, useRef, useState } from 'react';
import type { Element, Model, Term } from './types';

// The ⌘K search palette. cmdk does the filtering, ranking and keyboard
// handling; this file only says what can be found and where it leads.

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  model: Model | null;
  views: { view: string; title: string }[];
  onView: (view: string) => void;
  onElement: (e: Element) => void;
  onTerm: (t: Term) => void;
  onFlow: (id: string) => void;
}

const words = (...xs: (string | string[] | undefined)[]) => xs.flat().filter((x): x is string => !!x);

/**
 * Rank a match. The first keyword is always the name: a name that starts
 * with the query beats a word in the name, which beats the other fields.
 */
function rank(value: string, search: string, keywords: string[] = []): number {
  const s = search.trim().toLowerCase();
  if (!s) return 1;
  const name = (keywords[0] ?? '').toLowerCase();
  const rest = [value.replace(/^\w+ /, ''), ...keywords.slice(1)].join(' ').toLowerCase();
  const wordStart = (h: string) => h.split(/[\s\-_/.()]+/).some((w) => w.startsWith(s));
  if (name.startsWith(s)) return 1;
  if (wordStart(name)) return 0.9;
  if (name.includes(s)) return 0.7;
  if (wordStart(rest)) return 0.5;
  return rest.includes(s) ? 0.3 : 0;
}

export function Search({ open, onOpenChange, model, views, onView, onElement, onTerm, onFlow }: Props) {
  const name = (id?: string) => (id ? (model?.elements.find((e) => e.id === id)?.name ?? id) : undefined);
  const contextName = (id?: string) => (id ? (model?.contexts?.find((c) => c.id === id)?.name ?? id) : undefined);
  // Close first, then jump: the palette should never stay over the result.
  const go = (f: () => void) => () => (onOpenChange(false), f());
  const [query, setQuery] = useState('');
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (open) setQuery('');
  }, [open]);

  return (
    <Command.Dialog open={open} onOpenChange={onOpenChange} label="Search the model" className="search" filter={rank}>
      <Command.Input
        value={query}
        // Keep the best match in sight as the results change.
        onValueChange={(v) => (setQuery(v), list.current?.scrollTo(0, 0))}
        placeholder="Search elements, views, contexts, terms, flows…" />
      <Command.List ref={list}>
        <Command.Empty>Nothing matches.</Command.Empty>
        <Command.Group heading="Elements">
          {model?.elements.map((e) => (
            <Command.Item
              key={e.id}
              value={`element ${e.id}`}
              keywords={words(e.name, e.type, e.technology, e.team, e.tags)}
              onSelect={go(() => onElement(e))}
            >
              <span className="search-name">{e.name}</span>
              <span className="search-meta">
                {e.external ? 'external ' : ''}
                {e.type ?? e.kind}
                {e.parent && ` in ${name(e.parent)}`}
                {e.technology && ` · ${e.technology}`}
              </span>
            </Command.Item>
          ))}
        </Command.Group>
        <Command.Group heading="Views">
          {views.map((v) => (
            <Command.Item key={v.view} value={`view ${v.view}`} keywords={[v.title]} onSelect={go(() => onView(v.view))}>
              <span className="search-name">{v.title}</span>
              <span className="search-meta">view</span>
            </Command.Item>
          ))}
        </Command.Group>
        <Command.Group heading="Bounded contexts">
          {model?.contexts?.map((c) => (
            <Command.Item key={c.id} value={`context ${c.id}`} keywords={words(c.name, c.type, c.team)} onSelect={go(() => onView(`domain:${c.id}`))}>
              <span className="search-name">{c.name}</span>
              <span className="search-meta">{c.type ? `${c.type} domain` : 'context'}</span>
            </Command.Item>
          ))}
        </Command.Group>
        <Command.Group heading="Language">
          {model?.terms?.map((t) => (
            <Command.Item key={t.id} value={`term ${t.id}`} keywords={words(t.name, t.aliases, t.avoid, t.kind)} onSelect={go(() => onTerm(t))}>
              <span className="search-name">{t.name}</span>
              <span className="search-meta">
                {(t.kind ?? 'term').replace('-', ' ')}
                {t.context && ` in ${contextName(t.context)}`}
              </span>
            </Command.Item>
          ))}
        </Command.Group>
        <Command.Group heading="Flows">
          {model?.flows.map((f) => (
            <Command.Item key={f.id} value={`flow ${f.id}`} keywords={words(f.name)} onSelect={go(() => onFlow(f.id))}>
              <span className="search-name">{f.name}</span>
              <span className="search-meta">flow · {f.steps.length} steps</span>
            </Command.Item>
          ))}
        </Command.Group>
      </Command.List>
    </Command.Dialog>
  );
}
