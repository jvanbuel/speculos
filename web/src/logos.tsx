import { useEffect, useState } from 'react';

// Simple Icons (CC0): one lazy chunk per brand, loaded the first time it is drawn.
const ICONS = import.meta.glob<string>('/node_modules/simple-icons/icons/*.svg', { query: '?raw', import: 'default' });
/** Every bundled logo name, for suggestions. */
export const LOGO_NAMES = Object.keys(ICONS).map((k) => k.slice(k.lastIndexOf('/') + 1, -4));
const loader = (slug: string) => ICONS[`/node_modules/simple-icons/icons/${slug}.svg`];

/** Common short names for brands Simple Icons files under a longer slug. */
const ALIASES: Record<string, string> = {
  kafka: 'apachekafka',
  spark: 'apachespark',
  airflow: 'apacheairflow',
  flink: 'apacheflink',
  cassandra: 'apachecassandra',
  hadoop: 'apachehadoop',
  k8s: 'kubernetes',
  postgres: 'postgresql',
  mongo: 'mongodb',
  node: 'nodedotjs',
  nodejs: 'nodedotjs',
  js: 'javascript',
  ts: 'typescript',
  golang: 'go',
  elastic: 'elasticsearch',
  vue: 'vuedotjs',
  nextjs: 'nextdotjs',
};

/** Simple Icons' own rule for turning a brand title into a file name. */
export function slugOf(title: string): string {
  const s = title
    .toLowerCase()
    .replace(/\+/g, 'plus')
    .replace(/\./g, 'dot')
    .replace(/&/g, 'and')
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '')
    .replace(/[^a-z\d]/g, '');
  return ALIASES[s] ?? s;
}

export type Logo = { kind: 'url'; href: string } | { kind: 'icon'; slug: string };

const isUrl = (s: string) => /^(https?:|data:image\/|\/)/.test(s);

/**
 * The logo for a node: its `icon` (a URL or a technology name), else the
 * first word of its technology that names a known brand. Only for elements:
 * contexts and terms put other text in `technology`.
 */
export function logoFor(n: { kind: string; icon?: string | null; technology?: string | null }): Logo | null {
  const icon = n.icon?.trim();
  if (icon) {
    if (isUrl(icon)) return { kind: 'url', href: icon };
    const slug = slugOf(icon.replace(/^tech:/, ''));
    return loader(slug) ? { kind: 'icon', slug } : null;
  }
  if (!['system', 'container', 'component'].includes(n.kind) || !n.technology) return null;
  // Each listed item ("Rust, axum") and its first word ("Databricks lakehouse"),
  // not every word, so a descriptive technology text does not pick a random brand.
  const items = n.technology.split(/[,/;|()+&]|\s+and\s+/).map((s) => s.trim()).filter(Boolean);
  for (const w of [n.technology, ...items.flatMap((i) => [i, i.split(/\s+/)[0]])]) {
    const slug = slugOf(w);
    if (slug.length > 1 && loader(slug)) return { kind: 'icon', slug };
  }
  return null;
}

const paths = new Map<string, string>();

/** The SVG path of a Simple Icons brand, or null while it loads. */
export function useIconPath(slug: string | null): string | null {
  const [, rerender] = useState(0);
  useEffect(() => {
    if (!slug || paths.has(slug)) return;
    let live = true;
    loader(slug)?.().then((svg) => {
      paths.set(slug, /<path d="([^"]+)"/.exec(svg)?.[1] ?? '');
      if (live) rerender((n) => n + 1);
    });
    return () => {
      live = false;
    };
  }, [slug]);
  return slug ? (paths.get(slug) ?? null) : null;
}

/** A logo drawn in a `size` square at (x, y), tinted with `color`. */
export function LogoMark({ logo, x, y, size, color }: { logo: Logo; x: number; y: number; size: number; color: string }) {
  const d = useIconPath(logo.kind === 'icon' ? logo.slug : null);
  if (logo.kind === 'url') return <image href={logo.href} x={x} y={y} width={size} height={size} preserveAspectRatio="xMidYMid meet" />;
  if (!d) return null;
  return <path d={d} transform={`translate(${x}, ${y}) scale(${size / 24})`} fill={color} />;
}
