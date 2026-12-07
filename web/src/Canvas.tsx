import { forwardRef, useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { Glyph } from './icons';
import { LogoMark, logoFor, type Logo } from './logos';
import { DESC_LINE, FONT, KIND_Y, NAME_Y, TECH_Y, descStart, hasLexicon, lexiconY, measure, shapeTop, type Layout, type PlacedEdge, type PlacedNode, type Point } from './layout';
import { accent, STATUS, SUBDOMAIN_LABEL, TERM_LABEL, type Paint } from './theme';
import { archetypeOf, type FlowHighlight, type SubdomainType, type TermKind, type ViewDiff } from './types';

export interface CanvasHandle {
  fit: (animate?: boolean) => void;
  exportSvg: () => string;
}

interface Props {
  layout: Layout | null;
  /** The view the layout was computed for (may lag behind viewKey). */
  layoutKey?: string;
  viewKey: string;
  paint: Paint;
  selected: string | null;
  flow?: FlowHighlight[];
  flowStep: number;
  /** What differs from the base revision, when the view is a diff. */
  diff?: ViewDiff;
  onSelect: (id: string | null) => void;
  onZoom: (view: string) => void;
  /** Centre and highlight node `id` once `view` is laid out; `n` makes each request new. */
  focus?: { id: string; view: string; n: number } | null;
}

interface Transform {
  x: number;
  y: number;
  k: number;
}

const EDGE = 'var(--c-5d6b85)';
const EDGE_HI = 'var(--c-e2e8f0)';
const FLOW = 'var(--c-fbbf24)';
const TRANSLATION = 'var(--c-b9a3ff)';
const INK = '#1b1608';

function roundedPath(pts: Point[], r = 10): string {
  if (pts.length < 2) return '';
  let d = `M${pts[0].x},${pts[0].y}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const p = pts[i - 1], c = pts[i], n = pts[i + 1];
    const d1 = Math.hypot(c.x - p.x, c.y - p.y), d2 = Math.hypot(n.x - c.x, n.y - c.y);
    const rr = Math.min(r, d1 / 2, d2 / 2);
    const a = { x: c.x - ((c.x - p.x) / d1) * rr, y: c.y - ((c.y - p.y) / d1) * rr };
    const b = { x: c.x + ((n.x - c.x) / d2) * rr, y: c.y + ((n.y - c.y) / d2) * rr };
    d += ` L${a.x},${a.y} Q${c.x},${c.y} ${b.x},${b.y}`;
  }
  const last = pts[pts.length - 1];
  return `${d} L${last.x},${last.y}`;
}

function midpoint(pts: Point[]): Point {
  let total = 0;
  for (let i = 1; i < pts.length; i++) total += Math.hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y);
  let half = total / 2;
  for (let i = 1; i < pts.length; i++) {
    const seg = Math.hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y);
    if (half <= seg) {
      const t = seg ? half / seg : 0;
      return { x: pts[i - 1].x + (pts[i].x - pts[i - 1].x) * t, y: pts[i - 1].y + (pts[i].y - pts[i - 1].y) * t };
    }
    half -= seg;
  }
  return pts[0];
}

/** Tab to a node, Enter selects it, Shift+Enter opens the level inside. */
function keyboard(name: string, onSelect: () => void, onZoom: () => void) {
  return {
    tabIndex: 0,
    role: 'button',
    'aria-label': name,
    onKeyDown: (e: React.KeyboardEvent) => {
      if (e.key !== 'Enter' && e.key !== ' ') return;
      e.preventDefault();
      if (e.shiftKey) onZoom();
      else onSelect();
    },
  };
}

/** Below this zoom, nodes show only their name, at a size you can read. */
const FAR_K = 0.6;
/** Fitting a view never zooms out further than this. */
const MIN_FIT_K = 0.4;

/** Words of `text` in at most `max` lines of `width`, the last one cut with an ellipsis. */
function wrap(text: string, width: number, font: string, max: number): string[] {
  const lines: string[] = [];
  let cur = '';
  for (const w of text.split(/\s+/)) {
    const next = cur ? `${cur} ${w}` : w;
    if (measure(next, font) <= width || !cur) cur = next;
    else {
      lines.push(cur);
      cur = w;
    }
  }
  if (cur) lines.push(cur);
  if (lines.length <= max) return lines.map((l) => truncate(l, width, font));
  return [...lines.slice(0, max - 1), truncate(lines.slice(max - 1).join(' '), width, font)];
}

/** A zoomed-out node: logo and name only, the name about 13px on screen. */
function FarLabel({ p, k, color, logo, type, deprecated }: { p: PlacedNode; k: number; color: string; logo: Logo | null; type: string; deprecated: boolean }) {
  const size = Math.min(Math.max(13 / k, 15), 40);
  const font = `650 ${size}px ${FONT}`;
  // People already draw their head above the box.
  const icon = ['person', 'team', 'role'].includes(type) ? 0 : size * 0.75;
  const lines = wrap(p.node.name, p.w - 28, font, Math.max(1, Math.min(3, Math.floor((p.h - icon - 12) / (size * 1.1)))));
  const blockH = icon + 6 + lines.length * size * 1.1;
  const y0 = (p.h - blockH) / 2;
  return (
    <g pointerEvents="none">
      {icon > 0 && (logo ? <LogoMark logo={logo} x={p.w / 2 - icon / 2} y={y0} size={icon} color={color} /> : <Glyph name={type} x={p.w / 2 - icon / 2} y={y0} size={icon} color={color} />)}
      {lines.map((l, i) => (
        <text key={i} x={p.w / 2} y={y0 + icon + 6 + (i + 0.85) * size * 1.1} textAnchor="middle" fill="var(--c-f1f5f9)" fontSize={size} fontWeight={650} fontFamily={FONT} textDecoration={deprecated ? 'line-through' : undefined}>
          {l}
        </text>
      ))}
    </g>
  );
}

/** Cut `text` with an ellipsis to fit `width`; `spacing` is extra px per character (letter-spacing). */
function truncate(text: string, width: number, font: string, spacing = 0): string {
  const w = (s: string) => measure(s, font) + s.length * spacing;
  if (w(text) <= width) return text;
  let t = text;
  while (t.length > 1 && w(`${t}…`) > width) t = t.slice(0, -1);
  return `${t}…`;
}

/** Outline of a node, by archetype. */
function outline(type: string, kind: string, w: number, h: number): { d: string; extra?: string } {
  const r = kind === 'system' ? 18 : 14;
  const rect = (y0: number, rr: number) =>
    `M${rr},${y0} H${w - rr} Q${w},${y0} ${w},${y0 + rr} V${h - rr} Q${w},${h} ${w - rr},${h} H${rr} Q0,${h} 0,${h - rr} V${y0 + rr} Q0,${y0} ${rr},${y0} Z`;
  switch (type) {
    case 'person':
    case 'team':
    case 'role':
      return { d: rect(20, 22) };
    case 'database':
    case 'cache':
    case 'repository': {
      const ry = 10;
      return {
        d: `M0,${ry} A${w / 2},${ry} 0 0 1 ${w},${ry} V${h - ry} A${w / 2},${ry} 0 0 1 0,${h - ry} Z`,
        extra: `M0,${ry} A${w / 2},${ry} 0 0 0 ${w},${ry}`,
      };
    }
    case 'queue':
    case 'topic': {
      const rx = 22;
      return {
        d: `M${rx},0 H${w - rx} A${rx},${h / 2} 0 0 1 ${w - rx},${h} H${rx} A${rx},${h / 2} 0 0 1 ${rx},0 Z`,
        extra: `M${w - rx},0 A${rx},${h / 2} 0 0 0 ${w - rx},${h}`,
      };
    }
    case 'file':
    case 'library': {
      const f = 18;
      return { d: `M10,0 H${w - f} L${w},${f} V${h - 10} Q${w},${h} ${w - 10},${h} H10 Q0,${h} 0,${h - 10} V10 Q0,0 10,0 Z`, extra: `M${w - f},0 V${f} H${w}` };
    }
    case 'function':
    case 'gateway': {
      const c = 14;
      return { d: `M${c},0 H${w - c} L${w},${c} V${h - c} L${w - c},${h} H${c} L0,${h - c} V${c} Z` };
    }
    case 'mobile':
      return { d: rect(0, 24), extra: `M${w / 2 - 14},8 H${w / 2 + 14}` };
    case 'component':
      return { d: rect(0, 10), extra: `M-6,18 h12 v10 h-12 z M-6,36 h12 v10 h-12 z` };
    default:
      return { d: rect(0, r) };
  }
}

/** A term of the ubiquitous language: an EventStorming sticky note. */
function TermNote({ p, color, selected, dim, onSelect, onZoom }: { p: PlacedNode; color: string; selected: boolean; dim: boolean; onSelect: () => void; onZoom: () => void }) {
  const n = p.node;
  const kind = (n.type ?? 'concept') as TermKind;
  const glyph = kind === 'service' ? 'worker' : kind;
  const fold = 16;
  const w = p.w, h = p.h;
  const d = `M3,0 H${w - fold} L${w},${fold} V${h - 3} Q${w},${h} ${w - 3},${h} H3 Q0,${h} 0,${h - 3} V3 Q0,0 3,0 Z`;
  const ext = n.external;
  const aliases = n.aliases ?? [];
  const avoid = n.avoid ?? [];
  let lex: { text: string; bad: boolean }[] = [];
  if (aliases.length) lex.push({ text: `aka ${aliases.join(', ')}`, bad: false });
  for (const a of avoid) lex.push({ text: a, bad: true });
  // keep the lexicon line within the note
  let used = 0;
  lex = lex.filter((x) => (used += measure(x.text, `11px ${FONT}`) + 22) < w - 30);
  return (
    <g
      className={`node term${dim ? ' dim' : ''}`}
      style={{ transform: `translate(${p.x}px, ${p.y}px)` }}
      onClick={(e) => (e.stopPropagation(), onSelect())}
      onDoubleClick={(e) => (e.stopPropagation(), n.zoom && onZoom())}
      {...keyboard(n.name, onSelect, onZoom)}
    >
      <path d={d} transform="translate(3,4)" fill="#000" fillOpacity={0.35} />
      {selected && <path d={d} fill="none" stroke="var(--c-ffffff)" strokeWidth={6} strokeOpacity={0.35} />}
      <path d={d} fill={ext ? 'var(--c-0f1729)' : color} stroke={color} strokeWidth={ext ? 1.6 : 0} strokeDasharray={ext ? '6 4' : undefined} />
      {!ext && <path d={`M${w - fold},0 V${fold - 3} Q${w - fold},${fold} ${w - fold + 3},${fold} H${w} Z`} fill="#000" fillOpacity={0.18} />}
      <Glyph name={glyph} x={14} y={KIND_Y - 13} size={15} color={ext ? color : INK} />
      <text x={36} y={KIND_Y} fill={ext ? color : INK} fillOpacity={ext ? 1 : 0.72} fontSize={9.5} fontWeight={700} letterSpacing="0.09em" fontFamily={FONT}>
        {(TERM_LABEL[kind] ?? kind).toUpperCase()}
      </text>
      <text x={14} y={NAME_Y} fill={ext ? 'var(--c-f1f5f9)' : INK} fontSize={15.5} fontWeight={750} fontFamily={FONT}>
        {truncate(n.name, w - 28, `750 15.5px ${FONT}`)}
      </text>
      {n.technology && (
        <text x={14} y={TECH_Y} fill={ext ? 'var(--c-8ea0bd)' : INK} fillOpacity={ext ? 1 : 0.62} fontSize={11} fontStyle="italic" fontFamily={FONT}>
          {truncate(ext ? `in ${n.technology}` : n.technology, w - 28, `italic 11px ${FONT}`)}
        </text>
      )}
      {hasLexicon(n) && (
        <text x={14} y={lexiconY(n)} fontSize={11} fontFamily={FONT}>
          {lex.map((x, i) => (
            <tspan key={i} dx={i ? 10 : 0} fill={x.bad ? '#b4232c' : ext ? 'var(--c-a3b1c6)' : INK} fillOpacity={x.bad ? 1 : 0.7} textDecoration={x.bad ? 'line-through' : undefined} fontWeight={x.bad ? 600 : 400}>
              {x.bad ? `⊘ ${x.text}` : x.text}
            </tspan>
          ))}
        </text>
      )}
      {p.descLines.map((l, i) => (
        <text key={i} x={14} y={descStart(n) + i * DESC_LINE} fill={ext ? 'var(--c-a3b1c6)' : INK} fillOpacity={ext ? 1 : 0.86} fontSize={12} fontFamily={FONT}>
          {l}
        </text>
      ))}
      {n.zoom && (
        <text className="zoom-hint" x={14} y={h - 12} fill={color} fontSize={10.5} fontWeight={600} fontFamily={FONT} onClick={(e) => (e.stopPropagation(), onZoom())}>
          ⤢ open language
        </text>
      )}
    </g>
  );
}

/** A bounded context on the context map. */
function ContextShape({ p, color, selected, dim, onSelect, onZoom }: { p: PlacedNode; color: string; selected: boolean; dim: boolean; onSelect: () => void; onZoom: () => void }) {
  const n = p.node;
  const sub = (n.type ?? 'supporting') as SubdomainType;
  const r = 30;
  const w = p.w, h = p.h;
  const gid = `g-${n.id.replace(/[^a-zA-Z0-9_-]/g, '_')}`;
  const label = SUBDOMAIN_LABEL[sub].toUpperCase();
  const lw = measure(label, `700 9px ${FONT}`) + 16;
  return (
    <g
      className={`node context${dim ? ' dim' : ''}`}
      style={{ transform: `translate(${p.x}px, ${p.y}px)` }}
      onClick={(e) => (e.stopPropagation(), onSelect())}
      onDoubleClick={(e) => (e.stopPropagation(), n.zoom && onZoom())}
      {...keyboard(n.name, onSelect, onZoom)}
    >
      <defs>
        <radialGradient id={gid} cx="0.2" cy="0" r="1.1">
          <stop offset="0" stopColor={color} stopOpacity={sub === 'core' ? 0.32 : 0.2} />
          <stop offset="1" stopColor={color} stopOpacity={0.03} />
        </radialGradient>
      </defs>
      {sub === 'core' && <rect x={-6} y={-6} width={w + 12} height={h + 12} rx={r + 6} fill="none" stroke={color} strokeOpacity={0.35} strokeWidth={1.2} />}
      {selected && <rect width={w} height={h} rx={r} fill="none" stroke={color} strokeWidth={7} strokeOpacity={0.28} />}
      <rect width={w} height={h} rx={r} fill="var(--c-0f1729)" />
      <rect width={w} height={h} rx={r} fill={`url(#${gid})`} stroke={color} strokeOpacity={sub === 'generic' ? 0.55 : 0.85} strokeWidth={sub === 'core' ? 2 : 1.4} strokeDasharray={sub === 'generic' ? '6 5' : undefined} />
      <Glyph name="context" x={18} y={KIND_Y - 13} size={16} color={color} />
      <text x={42} y={KIND_Y} fill={color} fontSize={9.5} fontWeight={700} letterSpacing="0.09em" fontFamily={FONT}>
        BOUNDED CONTEXT
      </text>
      <g transform={`translate(${w - lw - 18}, ${KIND_Y - 13})`}>
        <rect width={lw} height={17} rx={8.5} fill={color} fillOpacity={sub === 'core' ? 0.9 : 0.16} stroke={color} strokeOpacity={0.7} />
        <text x={8} y={12} fontSize={9} fontWeight={700} letterSpacing="0.06em" fill={sub === 'core' ? INK : color} fontFamily={FONT}>
          {label}
        </text>
      </g>
      <text x={18} y={NAME_Y + 2} fill="var(--c-f8fafc)" fontSize={17} fontWeight={700} fontFamily={FONT}>
        {truncate(n.name, w - 36, `700 17px ${FONT}`)}
      </text>
      {n.technology && (
        <text x={18} y={TECH_Y + 2} fill="var(--c-8ea0bd)" fontSize={11} fontFamily={`ui-monospace, 'JetBrains Mono', SFMono-Regular, Menlo, monospace`}>
          {truncate(n.technology, w - 36, `11px ui-monospace, monospace`)}
        </text>
      )}
      {p.descLines.map((l, i) => (
        <text key={i} x={18} y={descStart(n) + 2 + i * DESC_LINE} fill="var(--c-a3b1c6)" fontSize={12} fontFamily={FONT}>
          {l}
        </text>
      ))}
      {n.team && (
        <text x={w - 20} y={h - 13} textAnchor="end" fill="var(--c-64748b)" fontSize={10} fontFamily={FONT}>
          {n.team}
        </text>
      )}
      {n.zoom && (
        <text className="zoom-hint" x={18} y={h - 13} fill={color} fontSize={10.5} fontWeight={600} fontFamily={FONT} onClick={(e) => (e.stopPropagation(), onZoom())}>
          {`⤢  ${n.childCount} term${n.childCount === 1 ? '' : 's'}`}
        </text>
      )}
    </g>
  );
}

function NodeShape({ p, color, selected, dim, onSelect, onZoom, k = 1 }: { p: PlacedNode; color: string; selected: boolean; dim: boolean; onSelect: () => void; onZoom: () => void; k?: number }) {
  const n = p.node;
  if (n.kind === 'term') return <TermNote p={p} color={color} selected={selected} dim={dim} onSelect={onSelect} onZoom={onZoom} />;
  if (n.kind === 'context') return <ContextShape p={p} color={color} selected={selected} dim={dim} onSelect={onSelect} onZoom={onZoom} />;
  const type = archetypeOf(n);
  const top = shapeTop(n);
  const { d, extra } = outline(type, n.kind, p.w, p.h);
  const status = n.status ?? 'existing';
  const kindLabel = n.external
    ? `EXTERNAL ${n.kind.toUpperCase()}`
    : type === n.kind
      ? n.kind.toUpperCase()
      : `${n.kind.toUpperCase()} · ${type.toUpperCase()}`;
  const badge = status !== 'existing' ? status.toUpperCase() : null;
  const badgeW = badge ? measure(badge, `700 9px ${FONT}`) + 14 : 0;
  const logo = logoFor(n);
  const gid = `g-${n.id.replace(/[^a-zA-Z0-9_-]/g, '_')}`;
  return (
    <g
      className={`node${dim ? ' dim' : ''}`}
      style={{ transform: `translate(${p.x}px, ${p.y}px)`, opacity: status === 'deprecated' ? 0.6 : undefined }}
      onClick={(e) => {
        e.stopPropagation();
        onSelect();
      }}
      onDoubleClick={(e) => {
        e.stopPropagation();
        onZoom();
      }}
      {...keyboard(n.name, onSelect, onZoom)}
    >
      <defs>
        <linearGradient id={gid} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor={color} stopOpacity={0.16} />
          <stop offset="0.55" stopColor={color} stopOpacity={0.05} />
          <stop offset="1" stopColor={color} stopOpacity={0.02} />
        </linearGradient>
      </defs>
      {selected && <path d={d} fill="none" stroke={color} strokeWidth={7} strokeOpacity={0.28} />}
      <path d={d} fill="var(--c-0f1729)" />
      <path d={d} fill={`url(#${gid})`} stroke={color} strokeOpacity={selected ? 1 : 0.7} strokeWidth={selected ? 2 : 1.4} strokeDasharray={status === 'proposed' ? '7 5' : undefined} />
      {extra && <path d={extra} fill={type === 'component' ? 'var(--c-0f1729)' : 'none'} stroke={color} strokeOpacity={0.7} strokeWidth={1.4} />}
      {(type === 'person' || type === 'team' || type === 'role') && (
        <g>
          <circle cx={p.w / 2} cy={20} r={19} fill="var(--c-0f1729)" stroke={color} strokeOpacity={0.7} strokeWidth={1.4} />
          <Glyph name={type} x={p.w / 2 - 10} y={10} size={20} color={color} />
        </g>
      )}
      {(type === 'webapp' || type === 'desktop') && (
        <g>
          <line x1={0} x2={p.w} y1={20} y2={20} stroke={color} strokeOpacity={0.35} />
          {[0, 1, 2].map((i) => (
            <circle key={i} cx={16 + i * 11} cy={10} r={3} fill={color} fillOpacity={0.55} />
          ))}
        </g>
      )}
      {k < FAR_K && <FarLabel p={p} k={k} color={color} logo={logo} type={type} deprecated={status === 'deprecated'} />}
      <g transform={`translate(0, ${top})`} display={k < FAR_K ? 'none' : undefined}>
        {!(type === 'person' || type === 'team' || type === 'role') && (
          <g>
            <circle cx={28} cy={KIND_Y - 4} r={13} fill={color} fillOpacity={0.14} />
            {logo ? <LogoMark logo={logo} x={20} y={KIND_Y - 12} size={16} color={color} /> : <Glyph name={type} x={20} y={KIND_Y - 12} size={16} color={color} />}
          </g>
        )}
        <text
          x={type === 'person' || type === 'team' || type === 'role' ? 16 : 50}
          y={KIND_Y}
          fill={color}
          fontSize={9.5}
          fontWeight={600}
          letterSpacing="0.09em"
          fontFamily={FONT}
        >
          {truncate(kindLabel, p.w - (type === 'person' || type === 'team' || type === 'role' ? 32 : 66) - (badge ? badgeW + 20 : 0), `600 9.5px ${FONT}`, 9.5 * 0.09)}
        </text>
        {badge && (
          <g transform={`translate(${p.w - 14 - measure(badge, `700 9px ${FONT}`) - 14}, ${KIND_Y - 13})`}>
            <rect width={measure(badge, `700 9px ${FONT}`) + 14} height={17} rx={8.5} fill={STATUS[status]} fillOpacity={0.16} stroke={STATUS[status]} strokeOpacity={0.6} />
            <text x={7} y={12} fontSize={9} fontWeight={700} letterSpacing="0.06em" fill={STATUS[status]} fontFamily={FONT}>
              {badge}
            </text>
          </g>
        )}
        <text x={16} y={NAME_Y} fill="var(--c-f1f5f9)" fontSize={15} fontWeight={650} fontFamily={FONT} textDecoration={status === 'deprecated' ? 'line-through' : undefined}>
          {truncate(n.name, p.w - 32, `650 15px ${FONT}`)}
        </text>
        {n.technology && (
          <text x={16} y={TECH_Y} fill="var(--c-8ea0bd)" fontSize={11} fontFamily={`ui-monospace, 'JetBrains Mono', SFMono-Regular, Menlo, monospace`}>
            {truncate(n.technology, p.w - 32, `11px ui-monospace, monospace`)}
          </text>
        )}
        {p.descLines.map((l, i) => (
          <text key={i} x={16} y={descStart(n) + i * DESC_LINE} fill="var(--c-a3b1c6)" fontSize={12} fontFamily={FONT}>
            {l}
          </text>
        ))}
      </g>
      {n.team && k >= FAR_K && (
        <text x={p.w - 16} y={p.h - (n.zoom ? 26 : 12) - (type === 'database' || type === 'cache' ? 8 : 0)} textAnchor="end" fill="var(--c-64748b)" fontSize={10} fontFamily={FONT}>
          {n.team}
        </text>
      )}
      {n.zoom && k >= FAR_K && (
        <g className="zoom-hint" onClick={(e) => (e.stopPropagation(), onZoom())}>
          <text x={16} y={p.h - 12 - (type === 'database' || type === 'cache' ? 8 : 0)} fill={color} fontSize={10.5} fontWeight={600} fontFamily={FONT}>
            {`⤢  ${n.childCount} inside`}
          </text>
        </g>
      )}
    </g>
  );
}

function Boundary({ p, color, selected, onSelect }: { p: PlacedNode; color: string; selected: boolean; onSelect: () => void }) {
  const n = p.node;
  const type = archetypeOf(n);
  const ctx = n.kind === 'context';
  const agg = n.kind === 'aggregate';
  const tag = agg
    ? 'AGGREGATE · CONSISTENCY BOUNDARY'
    : ctx
      ? `BOUNDED CONTEXT · ${SUBDOMAIN_LABEL[(n.type ?? 'supporting') as SubdomainType].toUpperCase()}`
      : `${n.kind.toUpperCase()} BOUNDARY${n.technology ? ` · ${n.technology.toUpperCase()}` : ''}`;
  const rx = ctx ? 34 : agg ? 12 : 22;
  return (
    <g className="boundary" transform={`translate(${p.x}, ${p.y})`} onClick={(e) => (e.stopPropagation(), onSelect())}>
      <rect
        width={p.w}
        height={p.h}
        rx={rx}
        fill={color}
        fillOpacity={ctx ? 0.07 : agg ? 0.06 : 0.045}
        stroke={color}
        strokeOpacity={selected ? 0.9 : ctx || agg ? 0.6 : 0.42}
        strokeWidth={selected ? 1.8 : agg ? 1.6 : 1.2}
        strokeDasharray={agg ? undefined : ctx ? '2 5' : '8 6'}
        strokeLinecap="round"
      />
      <rect width={p.w} height={46} rx={rx} fill={color} fillOpacity={0.05} />
      <Glyph name={ctx ? 'context' : type} x={20} y={15} size={16} color={color} />
      <text x={44} y={28} fill="var(--c-e2e8f0)" fontSize={14} fontWeight={650} fontFamily={FONT}>
        {n.name}
      </text>
      <text x={44 + measure(n.name, `650 14px ${FONT}`) + 10} y={28} fill={color} fontSize={9.5} fontWeight={600} letterSpacing="0.09em" fontFamily={FONT}>
        {tag}
      </text>
    </g>
  );
}

/** Point at distance `d` along a polyline, with the direction of travel there. */
function along(pts: Point[], d: number): { p: Point; vertical: boolean } {
  for (let i = 1; i < pts.length; i++) {
    const a = pts[i - 1], b = pts[i];
    const seg = Math.hypot(b.x - a.x, b.y - a.y);
    if (d <= seg || i === pts.length - 1) {
      const t = seg ? Math.min(1, d / seg) : 0;
      return { p: { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t }, vertical: Math.abs(b.y - a.y) > Math.abs(b.x - a.x) };
    }
    d -= seg;
  }
  return { p: pts[0], vertical: true };
}

/** U/D and pattern badges near one end of a context-map edge, drawn on the line. */
function EndBadge({ pts, labels, color }: { pts: Point[]; labels: string[]; color: string }) {
  if (!labels.length || pts.length < 2) return null;
  const text = labels.join(' · ');
  const w = measure(text, `700 10px ${FONT}`) + 14;
  const { p, vertical } = along(pts, w / 2 + 8);
  return (
    <g transform={`translate(${p.x}, ${p.y}) rotate(${vertical && w > 34 ? 90 : 0})`}>
      <rect x={-w / 2} y={-9} width={w} height={18} rx={9} fill="var(--c-0b1222)" stroke={color} strokeOpacity={0.85} />
      <text x={0} y={3.5} textAnchor="middle" fontSize={10} fontWeight={700} letterSpacing="0.04em" fill={color} fontFamily={FONT}>
        {text}
      </text>
    </g>
  );
}

function EdgeShape({ e, state, step, far }: { e: PlacedEdge; state: 'normal' | 'hi' | 'dim' | 'flow' | 'flow-current'; step?: number[]; far?: boolean }) {
  const ed = e.edge;
  const kind = ed.edgeKind ?? 'relationship';
  const proposed = ed.status === 'proposed';
  const base = kind === 'translation' ? TRANSLATION : kind === 'context-map' ? 'var(--c-8193b2)' : EDGE;
  const color = state === 'flow' || state === 'flow-current' ? FLOW : state === 'hi' ? EDGE_HI : proposed ? STATUS.proposed : base;
  const marker =
    kind === 'is-a'
      ? state === 'hi'
        ? 'isa-hi'
        : 'isa'
      : state === 'flow' || state === 'flow-current'
        ? 'flow'
        : state === 'hi'
          ? 'hi'
          : proposed
            ? 'proposed'
            : 'normal';
  const d = roundedPath(e.points);
  const dash = kind === 'translation' ? '2 5' : ed.interaction === 'async' ? '7 6' : ed.interaction === 'data' ? '1.5 5' : undefined;
  const noArrow = kind === 'translation' || kind === 'context-map';
  const pts = e.points;
  const l = e.label;
  const anchor = l ? { x: l.x + l.w / 2, y: l.y + l.h / 2 } : midpoint(e.points);
  return (
    <g className={`edge ${state}`}>
      <path d={d} fill="none" stroke="transparent" strokeWidth={14} />
      {state === 'flow-current' && <path d={d} fill="none" stroke={FLOW} strokeOpacity={0.25} strokeWidth={9} strokeLinecap="round" />}
      <path
        className={ed.interaction === 'async' ? 'flowing' : undefined}
        d={d}
        fill="none"
        stroke={color}
        strokeWidth={state === 'flow-current' ? 2.4 : kind === 'context-map' ? 2.4 : state === 'hi' || state === 'flow' ? 2 : 1.5}
        strokeDasharray={dash}
        strokeLinecap="round"
        markerEnd={noArrow ? undefined : `url(#arrow-${marker})`}
      >
        <title>{`${ed.label ?? ''}${ed.relationships.length > 1 ? `\n${ed.relationships.join('\n')}` : ''}`}</title>
      </path>
      {l && (ed.label || ed.technology) && !(far && (state === 'normal' || state === 'dim')) && (
        <g transform={`translate(${l.x}, ${l.y})`}>
          <rect width={l.w} height={l.h} rx={7} fill="var(--c-0b1222)" stroke={state === 'flow' || state === 'flow-current' ? FLOW : 'var(--c-26324d)'} strokeOpacity={state === 'flow' || state === 'flow-current' ? 0.7 : 1} />
          {ed.label && (
            <text
              x={l.w / 2}
              y={16}
              textAnchor="middle"
              fill={state === 'dim' ? 'var(--c-64748b)' : kind === 'translation' ? TRANSLATION : 'var(--c-d4dcea)'}
              fontSize={11.5}
              fontWeight={kind === 'context-map' ? 650 : 500}
              fontStyle={kind === 'translation' ? 'italic' : undefined}
              fontFamily={FONT}
            >
              {truncate(ed.label, l.w - 12, `500 11.5px ${FONT}`)}
            </text>
          )}
          {ed.technology && (
            <text x={l.w / 2} y={ed.label ? 30 : 16} textAnchor="middle" fill="var(--c-71819e)" fontSize={10.5} fontFamily={FONT}>
              {truncate(`[${ed.technology}]`, l.w - 12, `10.5px ${FONT}`)}
            </text>
          )}
        </g>
      )}
      {kind === 'context-map' && pts.length > 1 && (
        <>
          <EndBadge pts={pts} labels={ed.upstream ?? []} color={state === 'dim' ? 'var(--c-475569)' : 'var(--c-f8c76b)'} />
          <EndBadge pts={[...pts].reverse()} labels={ed.downstream ?? []} color={state === 'dim' ? 'var(--c-475569)' : 'var(--c-93c5fd)'} />
        </>
      )}
      {step?.map((s, i) => (
        <g key={s} transform={`translate(${(l ? l.x : anchor.x) - 12 + i * 22}, ${(l ? l.y : anchor.y) - 12})`}>
          <circle r={11} cx={0} cy={0} fill={FLOW} />
          <text textAnchor="middle" y={4} fontSize={11} fontWeight={800} fill="var(--c-1a1405)" fontFamily={FONT}>
            {s}
          </text>
        </g>
      ))}
    </g>
  );
}

export const Canvas = forwardRef<CanvasHandle, Props>(function Canvas({ layout, layoutKey, viewKey, paint, selected, flow, flowStep, diff, onSelect, onZoom, focus }, ref) {
  const svgRef = useRef<SVGSVGElement>(null);
  const [t, setT] = useState<Transform>({ x: 0, y: 0, k: 1 });
  // Exporting draws every node in full detail, whatever the zoom.
  const [exporting, setExporting] = useState(false);
  const rk = exporting ? 1 : t.k;
  const [animating, setAnimating] = useState(false);
  const [hover, setHover] = useState<string | null>(null);
  // A node highlighted as if hovered, after search jumped to it.
  const [spot, setSpot] = useState<string | null>(null);
  const lit = hover ?? spot;
  const focused = useRef(0);
  const drag = useRef<{ x: number; y: number; tx: number; ty: number; moved: boolean } | null>(null);
  const lastFitKey = useRef<string>('');

  const fit = useCallback(
    (animate = true) => {
      const svg = svgRef.current;
      if (!svg || !layout || !layout.width) return;
      const { width, height } = svg.getBoundingClientRect();
      const pad = 56;
      // Never fit below MIN_FIT_K: a big landscape opens readable, centred, and you pan.
      const k = Math.max(MIN_FIT_K, Math.min((width - pad * 2) / layout.width, (height - pad * 2) / layout.height, 1.15));
      const x = (width - layout.width * k) / 2;
      const y = layout.height * k + pad * 2 > height ? pad : (height - layout.height * k) / 2;
      setAnimating(animate);
      setT({ x, y, k });
      if (animate) setTimeout(() => setAnimating(false), 450);
    },
    [layout],
  );

  useEffect(() => setSpot(null), [viewKey]);

  // Once the layout for this view has arrived: centre a requested node, or
  // else fit the view (once per view).
  useEffect(() => {
    if (!layout || layoutKey !== viewKey) return;
    if (focus && focus.view === viewKey && focused.current !== focus.n) {
      focused.current = focus.n;
      const p = layout.nodes.find((x) => x.node.id === focus.id);
      const svg = svgRef.current;
      if (p && svg) {
        lastFitKey.current = viewKey;
        const { width, height } = svg.getBoundingClientRect();
        const k = 1;
        setAnimating(true);
        setT({ k, x: width / 2 - (p.x + p.w / 2) * k, y: height / 2 - (p.y + p.h / 2) * k });
        setTimeout(() => setAnimating(false), 450);
        setSpot(focus.id);
        return;
      }
    }
    if (lastFitKey.current !== viewKey) {
      lastFitKey.current = viewKey;
      fit(true);
    }
  }, [layout, layoutKey, viewKey, fit, focus]);

  useEffect(() => {
    const onResize = () => fit(false);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, [fit]);

  useEffect(() => {
    const svg = svgRef.current;
    if (!svg) return;
    const onWheel = (ev: WheelEvent) => {
      ev.preventDefault();
      const r = svg.getBoundingClientRect();
      const mx = ev.clientX - r.left, my = ev.clientY - r.top;
      setAnimating(false);
      setT((cur) => {
        if (!ev.ctrlKey && Math.abs(ev.deltaX) > Math.abs(ev.deltaY) * 0.5 && ev.deltaMode === 0 && Math.abs(ev.deltaX) > 0) {
          return { ...cur, x: cur.x - ev.deltaX, y: cur.y - ev.deltaY };
        }
        const factor = Math.exp(-ev.deltaY * (ev.ctrlKey ? 0.01 : 0.0015));
        const k = Math.max(0.15, Math.min(3, cur.k * factor));
        return { k, x: mx - ((mx - cur.x) * k) / cur.k, y: my - ((my - cur.y) * k) / cur.k };
      });
    };
    svg.addEventListener('wheel', onWheel, { passive: false });
    return () => svg.removeEventListener('wheel', onWheel);
  }, []);

  useImperativeHandle(ref, () => ({
    fit,
    exportSvg: () => {
      if (!layout || !svgRef.current) return '';
      flushSync(() => setExporting(true));
      const clone = svgRef.current.cloneNode(true) as SVGSVGElement;
      setExporting(false);
      const pad = 32;
      clone.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
      clone.setAttribute('viewBox', `${-pad} ${-pad} ${layout.width + pad * 2} ${layout.height + pad * 2}`);
      clone.setAttribute('width', String(layout.width + pad * 2));
      clone.setAttribute('height', String(layout.height + pad * 2));
      const world = clone.querySelector('.world') as SVGGElement | null;
      world?.setAttribute('style', '');
      clone.querySelectorAll('.node').forEach((g) => {
        const m = /translate\(([-\d.]+)px, ([-\d.]+)px\)/.exec((g as SVGGElement).style.transform);
        if (m) g.setAttribute('transform', `translate(${m[1]}, ${m[2]})`);
        (g as SVGGElement).style.transform = '';
      });
      clone.querySelector('.grid')?.remove();
      const bg = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
      bg.setAttribute('x', String(-pad));
      bg.setAttribute('y', String(-pad));
      bg.setAttribute('width', String(layout.width + pad * 2));
      bg.setAttribute('height', String(layout.height + pad * 2));
      bg.setAttribute('fill', 'var(--c-0b1020)');
      clone.insertBefore(bg, clone.firstChild);
      // A standalone SVG has no stylesheet, so bake in the current theme's colours.
      const css = getComputedStyle(document.documentElement);
      return new XMLSerializer().serializeToString(clone).replace(/var\((--[\w-]+)\)/g, (_, v) => css.getPropertyValue(v).trim());
    },
  }));

  // Flow state: which edges are part of the flow, up to the current step.
  const flowInfo = useMemo(() => {
    if (!flow || flowStep <= 0) return null;
    const steps = new Map<string, number[]>();
    const nodes = new Set<string>();
    let current: string | null = null;
    for (const s of flow) {
      if (s.index > flowStep) break;
      nodes.add(s.from);
      nodes.add(s.to);
      if (s.edge) {
        steps.set(s.edge, [...(steps.get(s.edge) ?? []), s.index]);
        if (s.index === flowStep) current = s.edge;
      }
    }
    return { steps, nodes, current };
  }, [flow, flowStep]);

  const connected = useMemo(() => {
    if (!lit || !layout) return null;
    const s = new Set<string>([lit]);
    for (const e of layout.edges) {
      if (e.edge.from === lit) s.add(e.edge.to);
      if (e.edge.to === lit) s.add(e.edge.from);
    }
    return s;
  }, [lit, layout]);

  const onPointerDown = (ev: React.PointerEvent) => {
    if (ev.button !== 0) return;
    setSpot(null);
    drag.current = { x: ev.clientX, y: ev.clientY, tx: t.x, ty: t.y, moved: false };
  };
  const onPointerMove = (ev: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const dx = ev.clientX - d.x, dy = ev.clientY - d.y;
    if (!d.moved && Math.abs(dx) + Math.abs(dy) > 3) {
      d.moved = true;
      // Capture only once panning starts: capturing on pointerdown retargets
      // the click to the svg, so nodes never see their click or double-click.
      (ev.currentTarget as Element).setPointerCapture(ev.pointerId);
    }
    if (d.moved) {
      setAnimating(false);
      setT((cur) => ({ ...cur, x: d.tx + dx, y: d.ty + dy }));
    }
  };
  const onPointerUp = () => {
    const d = drag.current;
    drag.current = null;
    if (d && !d.moved) onSelect(null);
  };

  return (
    <svg
      ref={svgRef}
      className={`canvas${drag.current?.moved ? ' dragging' : ''}`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
    >
      <defs>
        <pattern id="dots" width={24} height={24} patternUnits="userSpaceOnUse" patternTransform={`translate(${t.x},${t.y}) scale(${t.k})`}>
          <circle cx={1} cy={1} r={1} fill="var(--c-1d2840)" />
        </pattern>
        {(
          [
            ['normal', EDGE],
            ['hi', EDGE_HI],
            ['proposed', STATUS.proposed],
            ['flow', FLOW],
          ] as const
        ).map(([id, c]) => (
          <marker key={id} id={`arrow-${id}`} viewBox="0 0 10 10" refX={9} refY={5} markerWidth={7} markerHeight={7} orient="auto-start-reverse">
            <path d="M1,1.5 L9,5 L1,8.5 Q3,5 1,1.5 Z" fill={c} />
          </marker>
        ))}
        {(
          [
            ['isa', EDGE],
            ['isa-hi', EDGE_HI],
          ] as const
        ).map(([id, c]) => (
          <marker key={id} id={`arrow-${id}`} viewBox="0 0 12 12" refX={11} refY={6} markerWidth={11} markerHeight={11} orient="auto-start-reverse" markerUnits="userSpaceOnUse">
            <path d="M1,1 L11,6 L1,11 Z" fill="var(--c-0b1020)" stroke={c} strokeWidth={1.4} strokeLinejoin="round" />
          </marker>
        ))}
      </defs>
      <rect className="grid" width="100%" height="100%" fill="url(#dots)" />
      <g className={`world${animating ? ' animating' : ''}`} style={{ transform: `translate(${t.x}px, ${t.y}px) scale(${t.k})` }} key={viewKey}>
        {layout?.nodes
          .filter((p) => p.node.isBoundary)
          .map((p) => (
            <Boundary key={p.node.id} p={p} color={accent(p.node, paint)} selected={selected === p.node.id} onSelect={() => onSelect(p.node.id)} />
          ))}
        {layout?.edges.map((e) => {
          const flowSteps = flowInfo?.steps.get(e.edge.id);
          const state = flowInfo
            ? flowSteps
              ? flowInfo.current === e.edge.id
                ? 'flow-current'
                : 'flow'
              : 'dim'
            : connected
              ? connected.has(e.edge.from) && connected.has(e.edge.to) && (e.edge.from === lit || e.edge.to === lit)
                ? 'hi'
                : 'dim'
              : selected && (e.edge.from === selected || e.edge.to === selected)
                ? 'hi'
                : 'normal';
          const change = diff?.edges[e.edge.id];
          return (
            <g key={e.edge.id} className={change ? `diff-edge-${change}` : undefined}>
              <EdgeShape e={e} state={state} step={flowSteps} far={rk < FAR_K} />
            </g>
          );
        })}
        {layout?.nodes
          .filter((p) => !p.node.isBoundary)
          .map((p) => (
            <g key={p.node.id} className={diff?.nodes[p.node.id] ? `diff-${diff.nodes[p.node.id].change}` : undefined} onPointerEnter={() => (setSpot(null), setHover(p.node.id))} onPointerLeave={() => setHover((h) => (h === p.node.id ? null : h))}>
              <NodeShape
                p={p}
                color={accent(p.node, paint)}
                selected={selected === p.node.id}
                k={rk}
                dim={(flowInfo ? !flowInfo.nodes.has(p.node.id) : false) || (connected ? !connected.has(p.node.id) : false)}
                onSelect={() => onSelect(p.node.id)}
                onZoom={() => {
                  // A system without containers still has a level below the
                  // landscape: its context view.
                  const own = p.node.kind === 'system' && !p.node.external && viewKey !== `context:${p.node.id}`;
                  const target = p.node.zoom ?? (own ? `context:${p.node.id}` : undefined);
                  if (target) onZoom(target);
                }}
              />
              {diff?.nodes[p.node.id] && diff.nodes[p.node.id].change !== 'inside' && <ChangeMark p={p} k={rk} change={diff.nodes[p.node.id].change as 'added' | 'changed' | 'removed'} />}
              {!!diff?.nodes[p.node.id]?.inside && <InsideBadge p={p} n={diff.nodes[p.node.id].inside!} />}
            </g>
          ))}
      </g>
    </svg>
  );
});

/** "3 changes" on a node whose lower levels changed: where to drill in. */
function InsideBadge({ p, n }: { p: PlacedNode; n: number }) {
  const text = `${n} change${n === 1 ? '' : 's'}`;
  const w = measure(text, `600 10px ${FONT}`) + 14;
  return (
    <g className="inside-badge" transform={`translate(${p.x + p.w - w + 6}, ${p.y - 9})`} pointerEvents="none">
      <rect width={w} height={18} rx={9} />
      <text x={w / 2} y={12.5} textAnchor="middle" fontSize={10} fontWeight={600} fontFamily={FONT}>
        {text}
      </text>
    </g>
  );
}

const CHANGE_MARK = { added: '+', changed: '~', removed: '−' } as const;

/** A + ~ − mark on the top-left corner of a changed node, so the diff does not rely on colour alone. */
function ChangeMark({ p, k, change }: { p: PlacedNode; k: number; change: 'added' | 'changed' | 'removed' }) {
  // Keep it about 18px on screen when zoomed out.
  const s = Math.max(1, 0.9 / k);
  return (
    <g className={`change-mark ${change}`} transform={`translate(${p.x - 8 * s}, ${p.y - 8 * s}) scale(${s})`} pointerEvents="none">
      <title>{change}</title>
      <circle cx={9} cy={9} r={9} />
      <text x={9} y={13.5} textAnchor="middle" fontSize={14} fontWeight={700} fontFamily={FONT}>
        {CHANGE_MARK[change]}
      </text>
    </g>
  );
}
