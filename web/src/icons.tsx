// Archetype glyphs, 24×24, stroked. One small, consistent vocabulary.

const P: Record<string, string> = {
  person: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8z M4 21v-1a6 6 0 0 1 6-6h4a6 6 0 0 1 6 6v1',
  team: 'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7z M2 20v-.5A5.5 5.5 0 0 1 7.5 14h3a5.5 5.5 0 0 1 5.5 5.5v.5 M16 4.2a3.5 3.5 0 0 1 0 6.6 M18.5 14a5.5 5.5 0 0 1 3.5 5.1v.9',
  role: 'M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8z M5 21l2-6h10l2 6 M12 15v6',
  system: 'M3 4h18v16H3z M3 9h18 M8 9v11',
  service: 'M4 4h16v6H4z M4 14h16v6H4z M8 7h.01 M8 17h.01 M12 7h5 M12 17h5',
  webapp: 'M3 5h18v14H3z M3 9h18 M6 7h.01 M8.5 7h.01 M11 7h.01',
  mobile: 'M7 2h10v20H7z M11 18h2',
  desktop: 'M3 4h18v12H3z M8 20h8 M12 16v4',
  cli: 'M3 4h18v16H3z M7 10l3 2-3 2 M12 15h5',
  database: 'M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3z M4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6 M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3',
  cache: 'M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3z M4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6 M13 11l-3 4h4l-3 4',
  queue: 'M3 8h14 M3 12h14 M3 16h14 M17 6l4 6-4 6',
  topic: 'M12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2z M8.5 8.5a5 5 0 0 0 0 7 M15.5 8.5a5 5 0 0 1 0 7 M5.6 5.6a9 9 0 0 0 0 12.8 M18.4 5.6a9 9 0 0 1 0 12.8',
  storage: 'M4 7h16l-1.5 13h-13z M3 7c0-1.7 4-3 9-3s9 1.3 9 3',
  function: 'M7 20c3 0 3.5-4 4.5-8S13 4 16 4 M8 10h8 M14 14l5 6 M19 14l-5 6',
  gateway: 'M4 20V8l8-5 8 5v12 M9 20v-6h6v6 M2 12h4 M18 12h4',
  batch: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z M12 7v5l3 2',
  file: 'M6 2h8l5 5v15H6z M14 2v5h5 M9 13h7 M9 17h5',
  library: 'M5 4h4v16H5z M10 4h4v16h-4z M15.5 4.5l3.8-1 3.7 15.5-3.8 1z',
  component: 'M9 3h6v3a2 2 0 1 0 0 4v1h3v3a2 2 0 1 1 0 4v3H6v-3a2 2 0 1 0 0-4v-3h3V10a2 2 0 1 1 0-4z',
  module: 'M12 2l9 5v10l-9 5-9-5V7z M3 7l9 5 9-5 M12 12v10',
  controller: 'M4 6h16 M4 12h16 M4 18h16 M8 4v4 M16 10v4 M10 16v4',
  repository: 'M5 6c0-1.7 3.1-3 7-3s7 1.3 7 3-3.1 3-7 3-7-1.3-7-3z M5 6v12c0 1.7 3.1 3 7 3s7-1.3 7-3V6',
  worker: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z M12 2v3 M12 19v3 M4.9 4.9l2.1 2.1 M17 17l2.1 2.1 M2 12h3 M19 12h3 M4.9 19.1L7 17 M17 7l2.1-2.1',
  ui: 'M3 4h18v16H3z M3 9h18 M9 9v11',
  adapter: 'M9 2v6 M15 2v6 M6 8h12v4a6 6 0 0 1-12 0z M12 18v4',
  store: 'M3 4h18v5H3z M5 9v11h14V9 M10 13h4',
  // domain-driven design
  context: 'M12 3c5 0 9 2.2 9 5.5v7C21 18.8 17 21 12 21s-9-2.2-9-5.5v-7C3 5.2 7 3 12 3z M3 8.5C3 11.8 7 14 12 14s9-2.2 9-5.5',
  core: 'M12 3l2.6 5.6 6.1.7-4.5 4.2 1.2 6L12 16.6 6.6 19.5l1.2-6L3.3 9.3l6.1-.7z',
  supporting: 'M4 20h16 M6 20V10 M12 20V6 M18 20v-8',
  generic: 'M4 7h16v10H4z M8 7V5h8v2 M4 12h16',
  map: 'M3 6l6-3 6 3 6-3v15l-6 3-6-3-6 3z M9 3v15 M15 6v15',
  language: 'M4 5h10v8H8l-4 3z M10 13v3h6l4 3v-9h-6',
  aggregate: 'M12 2l9 5v10l-9 5-9-5V7z M3 7l9 5 9-5 M12 12v10',
  entity: 'M3 5h18v14H3z M7 10a2 2 0 1 0 4 0 2 2 0 0 0-4 0 M6 16c.5-1.5 1.6-2.2 3-2.2s2.5.7 3 2.2 M14 9h4 M14 13h4',
  'value-object': 'M12 3l8 9-8 9-8-9z M8 12h8',
  'domain-event': 'M13 2L4 14h7l-1 8 9-12h-7z',
  command: 'M6 4l13 8-13 8z',
  policy: 'M12 3v18 M5 21h14 M4 8h16 M4 8l-2.5 6a3 3 0 0 0 5 0z M20 8l-2.5 6a3 3 0 0 0 5 0z',
  'read-model': 'M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z',
  concept: 'M9 18h6 M10 21h4 M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 3z',
  avoid: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z M5.6 5.6l12.8 12.8',
  mic: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z M5 11a7 7 0 0 0 14 0 M12 18v3',
  history: 'M3.5 12a8.5 8.5 0 1 0 2.5-6 M3 4v4h4 M12 7.5V12l3 2',
  alert: 'M12 3.5l9 16H3z M12 10v4 M12 17v.5',
};

export function Glyph({ name, x, y, size = 16, color }: { name: string; x: number; y: number; size?: number; color: string }) {
  const d = P[name] ?? P.service;
  return (
    <g transform={`translate(${x},${y}) scale(${size / 24})`}>
      <path d={d} fill="none" stroke={color} strokeWidth={1.8} strokeLinecap="round" strokeLinejoin="round" />
    </g>
  );
}

export function Icon({ name, size = 16, color = 'currentColor' }: { name: string; size?: number; color?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" style={{ flex: 'none' }}>
      <path d={P[name] ?? P.service} fill="none" stroke={color} strokeWidth={1.8} strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}
