/* Woffices Docs — prototipo navegable de la interfaz.
   Vanilla JS, sin dependencias ni red. Los datos viven en memoria. */
(() => {
  'use strict';

  const WD = window.WD;
  const { TINTS, TAG_COLORS, STATUS, KIND_META, READER_KIND } = WD;
  const DOCS = WD.DOCS.map(d => ({ ...d, tags: [...d.tags] }));
  const NOW = new Date('2026-12-06T12:00:00');
  const ROUTES = ['biblioteca', 'buscar', 'lector', 'onboarding', 'ajustes', 'kit'];
  const PAGE_SAMPLES = 2;

  /* ------------------------------------------------------------------ */
  /* 1. Utilidades                                                      */
  /* ------------------------------------------------------------------ */
  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  const esc = (value) => String(value).replace(/[&<>"']/g, ch => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'
  }[ch]));

  const norm = (value) => String(value)
    .normalize('NFD').replace(/[\u0300-\u036f]/g, '')
    .toLowerCase().trim();

  const hashStr = (value) => {
    let h = 2166136261;
    for (let i = 0; i < value.length; i += 1) {
      h ^= value.charCodeAt(i);
      h = Math.imul(h, 16777619);
    }
    return h >>> 0;
  };

  const clamp = (n, min, max) => Math.min(max, Math.max(min, n));
  const numFmt = new Intl.NumberFormat('es-ES');
  const dateFmt = new Intl.DateTimeFormat('es-ES', { day: 'numeric', month: 'short', year: 'numeric' });
  const fmtNum = (n) => numFmt.format(n);
  const fmtDate = (iso) => dateFmt.format(new Date(`${iso}T12:00:00`));
  const fmtBytes = (bytes) => {
    if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1).replace('.', ',')} GB`;
    if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(1).replace('.', ',')} MB`;
    return `${Math.round(bytes / 1000)} kB`;
  };
  const yearOf = (doc) => new Date(`${doc.modified}T12:00:00`).getFullYear();
  const daysAgo = (iso) => Math.round((NOW - new Date(`${iso}T12:00:00`)) / 86400000);

  const store = {
    get(key, fallback) {
      try {
        const raw = localStorage.getItem(`woffices.${key}`);
        return raw === null ? fallback : JSON.parse(raw);
      } catch { return fallback; }
    },
    set(key, value) {
      try { localStorage.setItem(`woffices.${key}`, JSON.stringify(value)); } catch { /* modo privado */ }
    }
  };

  /* ------------------------------------------------------------------ */
  /* 2. Iconografía (trazo 1,5 px, 24×24)                               */
  /* ------------------------------------------------------------------ */
  const ICONS = {
    search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.6-3.6"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/>',
    folderPlus: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/><path d="M12 11v5M9.5 13.5h5"/>',
    grid: '<rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/>',
    list: '<path d="M8 6h13M8 12h13M8 18h13"/><path d="M3 6h.01M3 12h.01M3 18h.01"/>',
    sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M19.1 4.9l-1.4 1.4M6.3 17.7l-1.4 1.4"/>',
    moon: '<path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8Z"/>',
    chevronLeft: '<path d="m15 18-6-6 6-6"/>',
    chevronRight: '<path d="m9 18 6-6-6-6"/>',
    chevronDown: '<path d="m6 9 6 6 6-6"/>',
    arrowLeft: '<path d="M19 12H5M12 19l-7-7 7-7"/>',
    arrowRight: '<path d="M5 12h14M12 5l7 7-7 7"/>',
    x: '<path d="M18 6 6 18M6 6l12 12"/>',
    more: '<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>',
    menu: '<path d="M4 7h16M4 12h16M4 17h16"/>',
    star: '<path d="m12 3 2.7 5.5 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.8 1-6.1L3.2 9.4l6.1-.9Z"/>',
    info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
    copy: '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>',
    trash: '<path d="M4 7h16M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2M6 7l1 13a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1l1-13"/>',
    settings: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9 7 7M17 17l2.1 2.1M19.1 4.9 17 7M7 17l-2.1 2.1"/>',
    keyboard: '<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M6 14h.01M18 14h.01M9 14h6"/>',
    panelRight: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M15 4v16"/>',
    bookOpen: '<path d="M2 4h6a4 4 0 0 1 4 4v12a3 3 0 0 0-3-3H2ZM22 4h-6a4 4 0 0 0-4 4v12a3 3 0 0 1 3-3h7Z"/>',
    zoomIn: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.6-3.6M11 8v6M8 11h6"/>',
    zoomOut: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.6-3.6M8 11h6"/>',
    check: '<path d="m4 12 5 5L20 6"/>',
    alertTriangle: '<path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"/><path d="M12 9v4M12 17h.01"/>',
    alertCircle: '<circle cx="12" cy="12" r="9"/><path d="M12 8v4M12 16h.01"/>',
    fileText: '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z"/><path d="M14 2v6h6M8 13h8M8 17h8M8 9h2"/>',
    fileWarning: '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z"/><path d="M14 2v6h6M12 11v4M12 18h.01"/>',
    tag: '<path d="M20.6 13.4 13.4 20.6a2 2 0 0 1-2.8 0L3 13V3h10l7.6 7.6a2 2 0 0 1 0 2.8Z"/><circle cx="7.5" cy="7.5" r="1"/>',
    refresh: '<path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/>',
    layers: '<path d="m12 2 9 5-9 5-9-5 9-5Z"/><path d="m3 12 9 5 9-5M3 17l9 5 9-5"/>',
    eye: '<path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/>',
    type: '<path d="M4 7V4h16v3M9 20h6M12 4v16"/>',
    palette: '<path d="M12 3a9 9 0 1 0 0 18c1.7 0 2.5-1 2.5-2.2 0-1.1-.8-1.8-.8-2.8 0-1 .8-1.8 1.8-1.8H18a3 3 0 0 0 3-3A9 9 0 0 0 12 3Z"/><circle cx="7.5" cy="10" r=".8"/><circle cx="10" cy="6.8" r=".8"/><circle cx="14.3" cy="6.8" r=".8"/>',
    command: '<path d="M9 6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3Z"/>',
    lock: '<rect x="4" y="10" width="16" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>',
    shield: '<path d="M12 3 4.5 6v5.5c0 4.2 3 7.9 7.5 9.5 4.5-1.6 7.5-5.3 7.5-9.5V6L12 3Z"/>',
    hardDrive: '<rect x="3" y="5" width="18" height="6" rx="2"/><rect x="3" y="13" width="18" height="6" rx="2"/><path d="M7 8h.01M7 16h.01"/>',
    monitor: '<rect x="3" y="4" width="18" height="13" rx="2"/><path d="M8 21h8M12 17v4"/>',
    help: '<circle cx="12" cy="12" r="9"/><path d="M9.5 9a2.5 2.5 0 1 1 4 2c-.9.6-1.5 1.1-1.5 2.5M12 17h.01"/>',
    filter: '<path d="M3 5h18l-7 8v6l-4 2v-8Z"/>',
    sliders: '<path d="M4 8h10M18 8h2M4 16h2M10 16h10"/><circle cx="16" cy="8" r="2"/><circle cx="8" cy="16" r="2"/>',
    shieldCheck: '<path d="M12 3 4.5 6v5.5c0 4.2 3 7.9 7.5 9.5 4.5-1.6 7.5-5.3 7.5-9.5V6L12 3Z"/><path d="m8.5 12 2.5 2.5 4.5-5"/>',
    clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
    image: '<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9" r="1.5"/><path d="m21 15-5-5L5 21"/>',
    play: '<path d="m8 5 11 7-11 7Z"/>',
    chevronUp: '<path d="m18 15-6-6-6 6"/>',
    home: '<path d="m3 10 9-7 9 7v10a1 1 0 0 1-1 1h-5v-7H9v7H4a1 1 0 0 1-1-1Z"/>',
    cornerDownRight: '<path d="M4 4v7a4 4 0 0 0 4 4h12M15 10l5 5-5 5"/>',
    map: '<path d="m3 6 6-3 6 3 6-3v15l-6 3-6-3-6 3Z"/><path d="M9 3v15M15 6v15"/>'
  };

  function icon(name, cls = '') {
    const path = ICONS[name] || ICONS.fileText;
    return `<svg class="icon ${cls}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${path}</svg>`;
  }
  function starIcon(filled) {
    return `<svg class="icon" viewBox="0 0 24 24" fill="${filled ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS.star}</svg>`;
  }
  function brandMark() {
    return `<svg viewBox="0 0 24 24" aria-hidden="true" fill="currentColor"><rect x="3.5" y="6" width="3.4" height="12" rx="0.6"/><rect x="10.3" y="3.5" width="3.4" height="14.5" rx="0.6"/><rect x="17.1" y="8" width="3.4" height="10" rx="0.6" opacity="0.55"/></svg>`;
  }

  /* ------------------------------------------------------------------ */
  /* 3. Estado                                                          */
  /* ------------------------------------------------------------------ */
  const state = {
    route: 'biblioteca',
    filter: 'todas',
    tag: null,
    tagsExpanded: false,
    sort: 'recent',
    view: 'grid',
    showDuplicates: false,
    degraded: false,
    query: '',
    searchScope: 'todo',
    searchFilters: new Set(),
    searchActive: 0,
    selection: [],
    detailsOpen: false,
    detailsId: null,
    readerId: null,
    readerPage: 1,
    readerZoom: 1,
    readerTheme: store.get('readerTheme', 'claro'),
    readerOutline: false,
    findOpen: false,
    findQuery: '',
    findHits: [],
    findIndex: 0,
    paletteOpen: false,
    paletteQuery: '',
    paletteActive: 0,
    menu: null,
    dialog: null,
    settingsSection: 'apariencia',
    onboardingStep: 0,
    onboardingFolders: new Set(['documentos', 'trabajo']),
    onboardingProgress: 0,
    onboardingTimer: null,
    themeMode: store.get('theme', 'dark'),
    density: store.get('density', 'comoda'),
    reduceMotion: store.get('reduceMotion', false),
    sidebarOpen: false,
    returnRoute: 'biblioteca',
    returnScroll: 0,
    restoreScroll: null,
    lastFocus: null,
    toastActions: new Map(),
    selectedResult: 0
  };

  /* ------------------------------------------------------------------ */
  /* 4. Tema, datos y etiquetas                                         */
  /* ------------------------------------------------------------------ */
  function resolvedTheme() {
    if (state.themeMode === 'system') {
      return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
    }
    return state.themeMode;
  }

  function applyTheme() {
    document.documentElement.dataset.theme = resolvedTheme();
    document.documentElement.classList.toggle('reduce-motion', !!state.reduceMotion);
    document.body.dataset.density = state.density;
    document.body.dataset.route = state.route;
    store.set('theme', state.themeMode);
    store.set('density', state.density);
    store.set('reduceMotion', state.reduceMotion);
    store.set('readerTheme', state.readerTheme);
  }

  function docById(id) { return DOCS.find(d => d.id === id) || null; }

  function isDuplicate(doc) { return !!doc.duplicateOf; }

  function isRecent(doc) {
    const d = daysAgo(doc.modified);
    return d >= 0 && d <= 30;
  }

  function matchesFilter(doc, filter = state.filter, tag = state.tag) {
    if (filter === 'todas') return true;
    if (filter === 'recientes') return isRecent(doc);
    if (filter === 'favoritos') return !!doc.favorite;
    if (filter === 'sinleer') return !doc.duplicateOf && doc.status === 'indexed' && !doc.progress;
    if (filter === 'fallidos') return doc.status === 'failed';
    if (filter === 'faltantes') return doc.status === 'missing';
    if (filter === 'sintexto') return doc.status === 'notext';
    if (filter === 'indexando') return doc.status === 'indexing';
    if (filter === 'tag') return doc.tags.includes(tag);
    return true;
  }

  function sortDocs(list) {
    const sorted = [...list];
    if (state.sort === 'title') sorted.sort((a, b) => a.title.localeCompare(b.title, 'es'));
    else if (state.sort === 'pages') sorted.sort((a, b) => b.pages - a.pages);
    else if (state.sort === 'added') sorted.sort((a, b) => b.added.localeCompare(a.added));
    else if (state.sort === 'size') sorted.sort((a, b) => b.bytes - a.bytes);
    else sorted.sort((a, b) => b.modified.localeCompare(a.modified));
    return sorted;
  }

  function filteredDocs() {
    let list = DOCS.filter(d => matchesFilter(d));
    if (!state.showDuplicates) list = list.filter(d => !d.duplicateOf);
    return sortDocs(list);
  }

  function allTags() {
    const map = new Map();
    DOCS.forEach(d => d.tags.forEach(t => map.set(t, (map.get(t) || 0) + 1)));
    return [...map.entries()]
      .map(([name, count]) => ({ name, count, tint: TAG_COLORS[name] || 'arena' }))
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name, 'es'));
  }

  function summary() {
    return DOCS.reduce((acc, d) => {
      acc.docs += 1;
      acc.pages += d.pages;
      acc.bytes += d.bytes;
      if (d.status === 'indexing') acc.queue += 1;
      if (d.status === 'failed') acc.failed += 1;
      if (d.status === 'missing') acc.missing += 1;
      if (d.status === 'notext') acc.notext += 1;
      return acc;
    }, { docs: 0, pages: 0, bytes: 0, queue: 0, failed: 0, missing: 0, notext: 0 });
  }

  function queueProgress() {
    const queued = DOCS.filter(d => d.status === 'indexing');
    if (!queued.length) return 1;
    return queued.reduce((sum, d) => sum + (d.jobProgress || 0.42), 0) / queued.length;
  }

  function tintFor(doc) {
    return TINTS[doc.tint] || TINTS[Object.keys(TINTS)[hashStr(doc.id) % 6]];
  }

  function kindFor(doc) {
    return KIND_META[doc.kind] || KIND_META.informe;
  }

  function templateFor(doc) {
    if (['failed', 'missing', 'notext'].includes(doc.status)) return 'fallback';
    return kindFor(doc).template;
  }

  function statusFor(doc) { return STATUS[doc.status] || STATUS.indexed; }

  function readingPage(doc) {
    return doc.progress ? Math.max(1, Math.round(doc.progress * doc.pages)) : 1;
  }

  function filterTitle() {
    if (state.filter === 'tag') return state.tag;
    return {
      todas: 'Todas', recientes: 'Recientes', favoritos: 'Favoritos', sinleer: 'Sin leer',
      fallidos: 'No se pudieron leer', faltantes: 'Archivos faltantes',
      sintexto: 'Sin texto reconocible', indexando: 'Indexando'
    }[state.filter] || 'Biblioteca';
  }

  function pageSubtitle(list) {
    const pages = list.reduce((n, d) => n + d.pages, 0);
    return `${list.length} ${list.length === 1 ? 'documento' : 'documentos'} · ${fmtNum(pages)} páginas`;
  }

  /* ------------------------------------------------------------------ */
  /* 5. Portadas: página enmarcada                                      */
  /* ------------------------------------------------------------------ */
  function pmLines() { return '<div class="pm-lines"></div>'; }

  function pageMini(doc, tpl) {
    const kind = kindFor(doc);
    const title = esc(doc.title);
    const long = doc.title.length > 26 ? ' pm-title--long' : '';
    const head = `<div class="pm-head"><span>${esc(kind.label)}</span><span>${yearOf(doc)}</span></div>`;
    const foot = `<div class="pm-foot"><span>${esc(doc.author)}</span><span>1</span></div>`;
    const kicker = `<div class="pm-kicker">${esc(kind.kicker)}</div>`;
    const titleEl = `<div class="pm-title${long}">${title}</div>`;

    if (tpl === 'fallback') {
      return `${head}<div class="pm-fallback">${icon('fileWarning')}<span>Sin vista previa</span></div>${foot}`;
    }
    if (tpl === 'contrato') {
      const clauses = Array.from({ length: 4 }, (_, i) =>
        `<div class="pm-clause"><span>${i + 1}.</span><i></i></div>`).join('');
      return `${head}${kicker}${titleEl}<div class="pm-rule" style="margin-left:auto;margin-right:auto"></div>
        <div class="pm-body"><div class="pm-label">PARTES Y OBJETO</div><div class="pm-clauses">${clauses}</div></div>${foot}`;
    }
    if (tpl === 'manual') {
      return `${head}${kicker}${titleEl}<div class="pm-rule"></div>
        <div class="pm-body"><div class="pm-figure"></div>${pmLines()}</div>${foot}`;
    }
    if (tpl === 'academico') {
      return `${head}${kicker}${titleEl}<div class="pm-body"><div class="pm-abstract"></div>
        <div class="pm-cols">${pmLines()}${pmLines()}</div></div>${foot}`;
    }
    if (tpl === 'factura') {
      return `${head}${kicker}${titleEl}<div class="pm-body"><div class="pm-table"></div><div class="pm-total"></div></div>${foot}`;
    }
    if (tpl === 'novela') {
      return `${head}<div class="pm-ornament"></div>${kicker}${titleEl}
        <div class="pm-body"><div class="pm-drop"><div class="pm-cap">${esc(doc.title.charAt(0))}</div>${pmLines()}</div></div>${foot}`;
    }
    if (tpl === 'plano') {
      return `${head}<div class="pm-kicker">${esc(kind.kicker)}</div>${titleEl}
        <div class="pm-body"><div class="pm-map"><div class="pm-titleblock"><b>${esc(doc.title.split(':')[0])}</b>Escala 1:25.000<br>Hoja 08 · 2026</div></div></div>${foot}`;
    }
    return `${head}${kicker}${titleEl}<div class="pm-rule"></div>
      <div class="pm-body"><div class="pm-cols">${pmLines()}${pmLines()}</div></div>${foot}`;
  }

  function coverHTML(doc, opts = {}) {
    const tint = tintFor(doc);
    const tpl = templateFor(doc);
    const mini = !!opts.mini;
    const progress = doc.progress ? `style="left:9px;right:auto;width:calc((100% - 18px) * ${doc.progress})"` : '';
    return `<div class="cover cover--${tpl}${mini ? ' cover--mini' : ''}"
      style="--tint-paper:${tint.paper};--tint-spine:${tint.spine};--tint-mark:${tint.mark}"
      aria-hidden="true">
      <span class="cover__spine"></span>
      <div class="cover__mat"><div class="page-mini">${pageMini(doc, tpl)}</div></div>
      ${doc.duplicateOf && !mini ? '<span class="cover__copy" title="Copia agrupada con el original">2</span>' : ''}
      ${doc.progress && !mini ? `<span class="cover__progress" ${progress}></span>` : ''}
    </div>`;
  }

  /* ------------------------------------------------------------------ */
  /* 6. Rutas                                                           */
  /* ------------------------------------------------------------------ */
  function parseRoute() {
    const raw = location.hash.replace(/^#\/?/, '').split('?')[0];
    return ROUTES.includes(raw) ? raw : 'biblioteca';
  }

  function go(route, opts = {}) {
    if (!ROUTES.includes(route)) route = 'biblioteca';
    if (route === 'lector' && !state.readerId) state.readerId = 'd01';
    if (route !== 'lector') state.readerOutline = false;
    const same = state.route === route;
    state.route = route;
    if (same) {
      renderAll();
      return;
    }
    if (opts.replace) {
      history.replaceState(null, '', `#${route}`);
      renderAll();
    } else {
      location.hash = route;
    }
  }

  function renderAll() {
    applyTheme();
    renderChrome();
    renderView();
    renderDetails();
    renderOverlays();
  }

  /* ------------------------------------------------------------------ */
  /* 7. Cromo: barra lateral, superior y de estado                      */
  /* ------------------------------------------------------------------ */
  function countFor(filter) {
    return DOCS.filter(d => !d.duplicateOf && matchesFilter(d, filter, null)).length;
  }

  function navButton({ route, filter, iconName, label, count, tagTint, tagName }) {
    const target = filter ? 'filter' : 'route';
    const isActive = filter
      ? state.route === 'biblioteca' && state.filter === filter && (filter !== 'tag' || state.tag === tagName)
      : state.route === route;
    const data = filter
      ? `data-act="filter" data-filter="${filter}"${tagName ? ` data-tag="${esc(tagName)}"` : ''}`
      : `data-act="go" data-route="${route}"`;
    const lead = tagName
      ? `<span class="tag-dot" style="--tag:${tagTint}"></span>`
      : icon(iconName);
    const countEl = (count !== undefined && count !== null)
      ? `<span class="nav-item__count">${fmtNum(count)}</span>` : '';
    const name = filter === 'tag' ? `Etiqueta ${label}` : label;
    return `<button class="nav-item${isActive ? ' is-active' : ''}" ${data}
      title="${esc(name)}${count !== undefined ? ` · ${fmtNum(count)}` : ''}" aria-label="${esc(name)}${count !== undefined ? `, ${fmtNum(count)}` : ''}"
      ${isActive ? 'aria-current="page"' : ''}>
      ${lead}<span class="nav-item__label">${esc(label)}</span>${countEl}
    </button>`;
  }

  function renderSidebar() {
    const tags = allTags();
    const shownTags = state.tagsExpanded ? tags : tags.slice(0, 7);
    const queue = summary().queue;
    const qp = Math.round(queueProgress() * 100);

    const indexCard = queue
      ? `<div class="index-card">
          <div class="index-card__top"><span class="dot"></span><span><strong>${queue}</strong> ${queue === 1 ? 'documento en cola' : 'documentos en cola'}</span></div>
          <div class="index-card__bar"><span style="width:${qp}%"></span></div>
          <div class="index-card__meta"><span>Extrayendo texto</span><span>${qp} %</span></div>
        </div>`
      : `<div class="index-card">
          <div class="index-card__top"><span class="dot" style="background:var(--success)"></span><span><strong>Índice al día</strong></span></div>
          <div class="index-card__bar"><span style="width:100%;background:var(--success)"></span></div>
          <div class="index-card__meta"><span>${fmtNum(summary().docs)} documentos</span><span>${fmtNum(summary().pages)} pág.</span></div>
        </div>`;

    const tagItems = shownTags.map(t => navButton({
      route: 'biblioteca', filter: 'tag', tagName: t.name, tagTint: `var(--tag-${t.tint}, ${tintCSS(t.tint)})`,
      label: t.name, count: t.count
    })).join('');

    return `<div class="sidebar__brand">
        <a class="brand" href="#biblioteca" data-act="go" data-route="biblioteca" aria-label="Woffices Docs, ir a la biblioteca">
          <span class="brand__mark">${brandMark()}</span>
          <span class="brand__text">
            <span class="brand__name">Woffices</span>
            <span class="brand__tag">Documentos</span>
          </span>
        </a>
      </div>

      <nav class="sidebar__scroll" aria-label="Secciones de la biblioteca">
        <div class="nav-section">
          <div class="nav-title"><span>Biblioteca</span></div>
          ${navButton({ route: 'biblioteca', filter: 'todas', iconName: 'home', label: 'Todas', count: countFor('todas') })}
          ${navButton({ route: 'biblioteca', filter: 'recientes', iconName: 'clock', label: 'Recientes', count: countFor('recientes') })}
          ${navButton({ route: 'biblioteca', filter: 'favoritos', iconName: 'star', label: 'Favoritos', count: countFor('favoritos') })}
          ${navButton({ route: 'biblioteca', filter: 'sinleer', iconName: 'bookOpen', label: 'Sin leer', count: countFor('sinleer') })}
        </div>

        <div class="nav-section">
          <div class="nav-title"><span>Estado</span></div>
          ${navButton({ route: 'biblioteca', filter: 'indexando', iconName: 'refresh', label: 'Indexando', count: countFor('indexando') })}
          ${navButton({ route: 'biblioteca', filter: 'fallidos', iconName: 'fileWarning', label: 'No se pudieron leer', count: countFor('fallidos') })}
          ${navButton({ route: 'biblioteca', filter: 'faltantes', iconName: 'alertCircle', label: 'Archivos faltantes', count: countFor('faltantes') })}
          ${navButton({ route: 'biblioteca', filter: 'sintexto', iconName: 'image', label: 'Sin texto', count: countFor('sintexto') })}
        </div>

        <div class="nav-section">
          <div class="nav-title">
            <span>Etiquetas</span>
            <button data-act="toggle-tags" aria-expanded="${state.tagsExpanded}">${state.tagsExpanded ? 'Menos' : `Ver ${tags.length}`}</button>
          </div>
          <div class="tag-list">${tagItems}</div>
        </div>
      </nav>

      <div class="sidebar__foot">
        ${indexCard}
        <div class="sidebar__tools">
          <button class="side-tool" data-act="import" title="Importar documentos (Ctrl+O)" aria-label="Importar documentos">${icon('folderPlus')}</button>
          <button class="side-tool" data-act="reconcile" title="Reconciliar biblioteca (F5)" aria-label="Reconciliar biblioteca">${icon('refresh')}</button>
          <button class="side-tool" data-act="go" data-route="ajustes" title="Ajustes (Ctrl+,)" aria-label="Ajustes">${icon('settings')}</button>
          <button class="side-tool" data-act="shortcuts" title="Atajos de teclado (F1)" aria-label="Atajos de teclado">${icon('keyboard')}</button>
          <span class="sidebar__version">v0.1</span>
        </div>
      </div>`;
  }

  function tintCSS(name) {
    const t = TINTS[name] || TINTS.arena;
    return t.spine;
  }

  function renderTopbar() {
    const theme = resolvedTheme();
    const total = DOCS.filter(d => !d.duplicateOf).length;
    return `<div class="topbar__left">
        <button class="icon-btn topbar__nav-toggle" data-act="open-nav" aria-label="Abrir navegación" aria-controls="sidebar" aria-expanded="${state.sidebarOpen}">${icon('menu')}</button>
        <div class="search" role="search">
          ${icon('search', 'search__icon')}
          <input id="q" class="search__input" type="search" autocomplete="off" spellcheck="false"
            placeholder="Buscar en ${total} documentos…" aria-label="Buscar en la biblioteca"
            value="${esc(state.query)}" data-role="search-input">
          ${state.query
            ? `<button class="search__clear" data-act="clear-search" aria-label="Borrar búsqueda">${icon('x', 'icon--sm')}</button>`
            : `<span class="search__hint"><kbd>Ctrl</kbd><kbd>K</kbd></span>`}
        </div>
      </div>
      <div class="topbar__right">
        <button class="btn" data-act="import">${icon('plus')}<span>Importar</span></button>
        <span class="view-actions__divider" aria-hidden="true"></span>
        <button class="icon-btn" data-act="toggle-theme" aria-label="Cambiar a tema ${theme === 'dark' ? 'claro' : 'oscuro'}" title="Tema ${theme === 'dark' ? 'claro' : 'oscuro'}">
          ${icon(theme === 'dark' ? 'sun' : 'moon')}
        </button>
        <button class="icon-btn" data-act="open-palette" aria-label="Abrir paleta de comandos" title="Paleta de comandos (Ctrl+K)">${icon('command')}</button>
        <button class="icon-btn" data-act="shortcuts" aria-label="Atajos de teclado" title="Atajos (F1)">${icon('help')}</button>
      </div>`;
  }

  function renderStatusbar() {
    const s = summary();
    const qp = Math.round(queueProgress() * 100);
    return `<div class="statusbar__left">
        <span class="dot" aria-hidden="true"></span>
        <span><b>${fmtNum(s.docs)}</b> documentos</span>
        <span class="statusbar__sep" aria-hidden="true"></span>
        <span class="hide-sm"><b>${fmtNum(s.pages)}</b> páginas</span>
        <span class="statusbar__sep hide-sm" aria-hidden="true"></span>
        <span class="hide-sm">${fmtBytes(s.bytes)}</span>
      </div>
      <div class="statusbar__center">
        ${s.queue
          ? `<span class="queue">${icon('refresh', 'icon--sm')} Indexando ${s.queue} · ${qp} %<span class="bar"><span style="width:${qp}%"></span></span></span>`
          : `<span>Índice al día · sin telemetría · datos locales</span>`}
      </div>
      <div class="statusbar__right">
        ${s.failed ? `<span title="Documentos que no se pudieron leer">${icon('alertTriangle', 'icon--sm')} ${s.failed}</span>` : ''}
        ${s.missing ? `<span title="Archivos no encontrados">${icon('fileWarning', 'icon--sm')} ${s.missing}</span>` : ''}
        <span class="statusbar__sep" aria-hidden="true"></span>
        <span class="hide-sm">Windows · x64</span>
        <span class="statusbar__sep hide-sm" aria-hidden="true"></span>
        <span class="hide-sm">v0.1 prototipo</span>
      </div>`;
  }

  function renderChrome() {
    const activeId = document.activeElement && document.activeElement.id;
    $('#sidebar').innerHTML = renderSidebar();
    $('.topbar').innerHTML = renderTopbar();
    $('.statusbar').innerHTML = renderStatusbar();
    $('#nav-scrim').hidden = !state.sidebarOpen;
    if (state.sidebarOpen) $('#sidebar').classList.add('is-open');
    else $('#sidebar').classList.remove('is-open');
    if (activeId === 'q') {
      const input = $('#q');
      if (input) {
        input.focus();
        const end = input.value.length;
        try { input.setSelectionRange(end, end); } catch { /* type=search */ }
      }
    }
  }

  /* ------------------------------------------------------------------ */
  /* 8. Enrutador de vistas                                             */
  /* ------------------------------------------------------------------ */
  const TITLES = {
    biblioteca: 'Biblioteca', buscar: 'Búsqueda', lector: 'Lector',
    onboarding: 'Primeros pasos', ajustes: 'Ajustes', kit: 'Kit de interfaz'
  };

  function renderView() {
    const view = $('#view');
    const route = state.route;
    document.title = `${TITLES[route] || 'Biblioteca'} — Woffices Docs`;

    if (route === 'biblioteca') view.innerHTML = renderLibrary();
    else if (route === 'buscar') view.innerHTML = renderSearch();
    else if (route === 'lector') view.innerHTML = renderReader();
    else if (route === 'onboarding') view.innerHTML = renderOnboarding();
    else if (route === 'ajustes') view.innerHTML = renderSettings();
    else if (route === 'kit') view.innerHTML = renderKit();

    if (state.restoreScroll !== null && (route === 'biblioteca' || route === 'buscar')) {
      view.scrollTop = state.restoreScroll;
      state.restoreScroll = null;
    }
  }

  /* ------------------------------------------------------------------ */
  /* 9. Biblioteca                                                      */
  /* ------------------------------------------------------------------ */
  function statusLine(doc) {
    if (doc.status === 'indexing') return `Extrayendo texto · ${Math.round((doc.jobProgress || 0.42) * 100)} %`;
    if (doc.duplicateOf) {
      const orig = docById(doc.duplicateOf);
      return `Copia de «${orig ? orig.title : 'otro documento'}»`;
    }
    const st = statusFor(doc);
    if (doc.status === 'indexed' && doc.progress) return `Leído ${Math.round(doc.progress * 100)} %`;
    return st.label;
  }

  function statusTone(doc) {
    if (doc.status === 'indexed') return doc.progress ? 'success' : '';
    return statusFor(doc).tone;
  }

  function resultStatusClass(doc) {
    const tone = statusTone(doc);
    return tone ? ` card-status--${tone}` : '';
  }

  function cardHTML(doc) {
    const selected = state.selection.includes(doc.id);
    const warn = ['failed', 'missing'].includes(doc.status);
    return `<article class="doc-card${selected ? ' is-selected' : ''}" data-id="${doc.id}">
      <button class="card-hit" data-act="open-details" data-id="${doc.id}"
        aria-label="Ver detalles de ${esc(doc.title)}" aria-pressed="${selected}"></button>
      ${coverHTML(doc)}
      <button class="card-more" data-act="menu-doc" data-id="${doc.id}"
        aria-label="Más acciones para ${esc(doc.title)}" aria-haspopup="menu">${icon('more', 'icon--sm')}</button>
      <div class="card-meta">
        <div class="card-title">${esc(doc.title)}${warn ? icon('alertTriangle', 'icon--sm') : ''}</div>
        <div class="card-sub">${esc(doc.author)} · ${fmtNum(doc.pages)} pág.</div>
        <div class="card-status${resultStatusClass(doc)}">
          <span class="dot" aria-hidden="true"></span>${esc(statusLine(doc))}
        </div>
      </div>
    </article>`;
  }

  function rowHTML(doc) {
    const selected = state.selection.includes(doc.id);
    const warn = ['failed', 'missing'].includes(doc.status);
    const tags = doc.tags.slice(0, 3).map(t =>
      `<span class="tag"><span class="tag-dot" style="--tag:${tintCSS(TAG_COLORS[t] || 'arena')}"></span>${esc(t)}</span>`).join('');
    return `<div class="doc-row${selected ? ' is-selected' : ''}" data-id="${doc.id}">
      <button class="row-hit" data-act="open-details" data-id="${doc.id}"
        aria-label="Ver detalles de ${esc(doc.title)}" aria-pressed="${selected}"></button>
      <div class="row-cover">${coverHTML(doc, { mini: true })}</div>
      <div class="row-main">
        <div class="row-title">${esc(doc.title)}${warn ? icon('alertTriangle', 'icon--sm') : ''}</div>
        <div class="row-path">${esc(doc.path)}</div>
      </div>
      <div class="row-tags">${tags}</div>
      <div class="row-meta"><b>${fmtNum(doc.pages)} pág.</b>${fmtBytes(doc.bytes)}</div>
      <div class="row-side">
        <span class="card-status${resultStatusClass(doc)}"><span class="dot" aria-hidden="true"></span>${esc(statusLine(doc))}</span>
        <button class="icon-btn icon-btn--sm row-more" data-act="menu-doc" data-id="${doc.id}"
          aria-label="Más acciones para ${esc(doc.title)}" aria-haspopup="menu">${icon('more', 'icon--sm')}</button>
      </div>
    </div>`;
  }

  function emptyState({ iconName, title, copy, actions = '' }) {
    return `<div class="empty">
      <div class="empty__icon">${icon(iconName)}</div>
      <h2>${esc(title)}</h2>
      <p>${copy}</p>
      ${actions ? `<div class="empty__actions">${actions}</div>` : ''}
    </div>`;
  }

  function emptyForFilter() {
    if (state.filter === 'tag') {
      return emptyState({
        iconName: 'tag', title: 'Sin documentos con esta etiqueta',
        copy: `No hay documentos marcados como «${esc(state.tag)}». Puedes añadir la etiqueta desde el panel de detalles.`,
        actions: `<button class="btn" data-act="show-all">Ver toda la biblioteca</button>`
      });
    }
    if (state.filter === 'fallidos') {
      return emptyState({
        iconName: 'fileWarning', title: 'Ningún documento fallido',
        copy: 'Todos los archivos se han podido leer. Si alguno falla, aparecerá aquí con una explicación.',
        actions: `<button class="btn" data-act="show-all">Volver a la biblioteca</button>`
      });
    }
    if (state.filter === 'faltantes') {
      return emptyState({
        iconName: 'alertCircle', title: 'Ningún archivo faltante',
        copy: 'Woffices comprueba que los PDF sigan en su ubicación. Ahora mismo están todos localizados.',
        actions: `<button class="btn" data-act="reconcile">Reconciliar ahora</button>`
      });
    }
    if (state.filter === 'favoritos') {
      return emptyState({
        iconName: 'star', title: 'Aún no hay favoritos',
        copy: 'Marca un documento con la estrella para tenerlo siempre a mano en esta sección.',
        actions: `<button class="btn" data-act="show-all">Explorar la biblioteca</button>`
      });
    }
    return emptyState({
      iconName: 'fileText', title: 'Aquí no hay nada todavía',
      copy: 'Importa una carpeta de PDF o cambia el filtro para ver otros documentos.',
      actions: `<button class="btn btn--primary" data-act="import">${icon('plus')}Importar carpeta</button>`
    });
  }

  function libraryBanner(list) {
    const s = summary();
    const issues = s.failed + s.missing;
    if (state.filter !== 'todas' || !issues) return '';
    return `<div class="banner" role="status">
      ${icon('alertTriangle')}
      <span><b>${issues} ${issues === 1 ? 'documento necesita' : 'documentos necesitan'} atención.</b>
      ${s.failed ? `${s.failed} sin poder leerse` : ''}${s.failed && s.missing ? ' y ' : ''}${s.missing ? `${s.missing} con el archivo movido o eliminado` : ''}.
      Los demás están indexados y listos.</span>
      <span class="banner__actions">
        ${s.failed ? `<button class="btn btn--sm" data-act="filter" data-filter="fallidos">Revisar</button>` : ''}
        ${s.missing ? `<button class="btn btn--sm" data-act="filter" data-filter="faltantes">Localizar</button>` : ''}
      </span>
    </div>`;
  }

  function renderLibrary() {
    const list = filteredDocs();
    const allCount = DOCS.filter(d => !d.duplicateOf).length;
    const hiddenDupes = DOCS.filter(d => d.duplicateOf && !state.showDuplicates).length;
    const title = state.filter === 'todas' ? 'Biblioteca' : (state.filter === 'tag' ? state.tag : filterTitle());
    const eyebrow = state.filter === 'tag' ? 'Etiqueta' : (state.filter === 'todas' ? 'Tus documentos' : 'Biblioteca');

    const body = list.length
      ? (state.view === 'grid'
        ? `<div class="doc-grid">${list.map(cardHTML).join('')}</div>`
        : `<div class="doc-list">${list.map(rowHTML).join('')}</div>`)
      : emptyForFilter();

    const foot = list.length ? `<div class="grid-foot">
        <span>Mostrando <b>${list.length}</b> de ${fmtNum(allCount)} documentos${hiddenDupes ? ` · ${hiddenDupes} ${hiddenDupes === 1 ? 'copia oculta' : 'copias ocultas'}` : ''}</span>
        ${hiddenDupes ? `<button data-act="toggle-dupes">${state.showDuplicates ? 'Ocultar copias' : 'Mostrar copias'}</button>` : ''}
      </div>` : '';

    return `<div class="library">
      <div class="view-head">
        <div class="view-head__text">
          <div class="eyebrow">${esc(eyebrow)}</div>
          <h1 class="view-title">${esc(title)}</h1>
          <p class="view-sub">${pageSubtitle(list)}${state.filter === 'todas' ? ' · ordenados por fecha de modificación' : ''}</p>
        </div>
        <div class="view-actions">
          <label class="select-wrap" title="Ordenar">
            ${icon('chevronDown')}
            <select class="select" data-role="sort" aria-label="Ordenar documentos">
              <option value="recent"${state.sort === 'recent' ? ' selected' : ''}>Más recientes</option>
              <option value="title"${state.sort === 'title' ? ' selected' : ''}>Título A–Z</option>
              <option value="pages"${state.sort === 'pages' ? ' selected' : ''}>Más páginas</option>
              <option value="added"${state.sort === 'added' ? ' selected' : ''}>Fecha de alta</option>
              <option value="size"${state.sort === 'size' ? ' selected' : ''}>Tamaño</option>
            </select>
          </label>
          <div class="segmented" role="group" aria-label="Vista">
            <button data-act="set-view" data-view="grid" aria-pressed="${state.view === 'grid'}" title="Cuadrícula">${icon('grid')}<span class="sr-only">Cuadrícula</span></button>
            <button data-act="set-view" data-view="list" aria-pressed="${state.view === 'list'}" title="Lista">${icon('list')}<span class="sr-only">Lista</span></button>
          </div>
          <span class="view-actions__divider" aria-hidden="true"></span>
          <button class="btn btn--primary" data-act="import">${icon('plus')}Importar</button>
        </div>
      </div>
      ${libraryBanner(list)}
      ${body}
      ${foot}
    </div>`;
  }

  /* ------------------------------------------------------------------ */
  /* 10. Búsqueda                                                       */
  /* ------------------------------------------------------------------ */
  function highlight(text, query) {
    const words = query.trim().split(/\s+/).filter(w => w.length > 1)
      .map(w => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
    if (!words.length) return esc(text);
    const re = new RegExp(`(${words.join('|')})`, 'gi');
    return text.split(re).map((part, i) => (i % 2 ? `<mark>${esc(part)}</mark>` : esc(part))).join('');
  }

  function searchDocs(query, scope = state.searchScope) {
    const q = norm(query);
    if (!q) return [];
    const words = q.split(/\s+/).filter(Boolean);
    const results = [];
    DOCS.forEach(doc => {
      if (doc.duplicateOf) return;
      const kind = kindFor(doc);
      const hayTitle = norm(doc.title);
      const hayAuthor = norm(doc.author);
      const hayTags = norm(doc.tags.join(' '));
      const hayBody = norm(`${doc.excerpt} ${kind.kicker} ${kind.label} ${doc.path}`);
      let score = 0;
      words.forEach(w => {
        if (hayTitle.includes(w)) score += 12;
        if (hayAuthor.includes(w)) score += 5;
        if (hayTags.includes(w)) score += 7;
        if (hayBody.includes(w)) score += 3;
      });
      if (!score) return;
      if (scope === 'titulo' && !words.every(w => hayTitle.includes(w))) return;
      if (scope === 'contenido' && !words.every(w => hayBody.includes(w))) return;
      if (scope === 'etiquetas' && !words.every(w => hayTags.includes(w))) return;
      results.push({
        doc, score,
        page: 1 + (hashStr(doc.id + q) % Math.max(1, doc.pages)),
        snippet: doc.excerpt
      });
    });
    return results.sort((a, b) => b.score - a.score || b.doc.modified.localeCompare(a.doc.modified));
  }

  const SCOPE_LABELS = { todo: 'Todo', titulo: 'Título y autor', contenido: 'Contenido', etiquetas: 'Etiquetas' };

  function searchResultHTML(hit, index) {
    const doc = hit.doc;
    const active = index === state.searchActive;
    return `<button class="result${active ? ' is-active' : ''}" data-act="select-result" data-index="${index}" data-id="${doc.id}">
      <span class="result__cover">${coverHTML(doc, { mini: true })}</span>
      <span class="result__main">
        <span class="result__top">
          <span class="result__title">${highlight(doc.title, state.query)}</span>
          <span class="result__page">pág. ${fmtNum(hit.page)}</span>
        </span>
        <span class="result__path">${esc(doc.path)}</span>
        <span class="result__snippet">${highlight(hit.snippet, state.query)}</span>
        <span class="result__foot">
          ${doc.tags.slice(0, 3).map(t => `<span class="tag"><span class="tag-dot" style="--tag:${tintCSS(TAG_COLORS[t] || 'arena')}"></span>${esc(t)}</span>`).join('')}
          <span class="card-status${resultStatusClass(doc)}"><span class="dot" aria-hidden="true"></span>${esc(statusFor(doc).label)}</span>
        </span>
      </span>
    </button>`;
  }

  function previewContext(doc, page) {
    const kind = READER_KIND[doc.kind] || READER_KIND.informe;
    return `<p>${highlight(kind.p2.slice(0, 210), state.query)}…</p>
      <p>${highlight(kind.p3.slice(0, 170), state.query)}…</p>
      <p class="preview-meta-page" style="margin-top:8px;font-size:10px;color:var(--text-muted)">pág. ${fmtNum(page)} de ${fmtNum(doc.pages)}</p>`;
  }

  function searchPreviewHTML(hit) {
    if (!hit) {
      return `<aside class="result-preview" aria-label="Previsualización">
        <p class="preview-sub">Selecciona un resultado para ver el contexto y abrirlo en el lector.</p>
      </aside>`;
    }
    const doc = hit.doc;
    return `<aside class="result-preview" aria-label="Previsualización del resultado">
      <div class="preview-cover">${coverHTML(doc)}</div>
      <div class="preview-title">${esc(doc.title)}</div>
      <div class="preview-sub">${esc(doc.author)} · ${fmtNum(doc.pages)} páginas</div>
      <div class="preview-actions">
        <button class="btn btn--primary" data-act="open-reader" data-id="${doc.id}" data-page="${hit.page}">${icon('bookOpen')}Abrir</button>
        <button class="btn" data-act="open-details" data-id="${doc.id}">${icon('info')}Detalles</button>
      </div>
      <div class="preview-context" aria-label="Contexto">${previewContext(doc, hit.page)}</div>
      <dl class="preview-meta">
        <div><dt>Ruta</dt><dd title="${esc(doc.path)}">${esc(doc.path)}</dd></div>
        <div><dt>Modificado</dt><dd>${fmtDate(doc.modified)}</dd></div>
        <div><dt>Tamaño</dt><dd>${fmtBytes(doc.bytes)}</dd></div>
        <div><dt>Estado</dt><dd>${esc(statusFor(doc).label)}</dd></div>
      </dl>
      <p class="set-hint" style="margin-top:10px">La búsqueda es local: el texto nunca sale del equipo.</p>
    </aside>`;
  }

  function searchLanding() {
    const recent = sortDocs(DOCS.filter(d => !d.duplicateOf)).slice(0, 4);
    const suggestions = ['presupuesto', 'contrato', 'memoria', 'factura 2025', 'aves', 'termodinámica'];
    return `<div class="search-landing">
      ${emptyState({
        iconName: 'search', title: 'Encuentra cualquier palabra',
        copy: 'Busca por título, autor, etiqueta o contenido completo. Los resultados se calculan en tu equipo y aparecen mientras escribes.'
      })}
      <div class="suggest-row">
        <span>Prueba con:</span>
        ${suggestions.map(s => `<button class="filter-chip" data-act="suggest" data-q="${s}">${esc(s)}</button>`).join('')}
      </div>
      <div class="recent-strip">
        <h2>Recientes</h2>
        <div class="recent-strip__grid">${recent.map(d => `<button class="doc-card" data-act="open-details" data-id="${d.id}" aria-label="${esc(d.title)}">${coverHTML(d)}</button>`).join('')}</div>
      </div>
    </div>`;
  }

  function renderSearch() {
    const hasQuery = !!state.query.trim();
    const results = hasQuery ? searchDocs(state.query) : [];
    if (state.searchActive >= results.length) state.searchActive = 0;
    const active = results[state.searchActive];

    const chips = Object.entries(SCOPE_LABELS).map(([key, label]) =>
      `<button class="filter-chip" data-act="set-scope" data-scope="${key}" aria-pressed="${state.searchScope === key}">${esc(label)}</button>`).join('');

    return `<div class="search-view">
      <div class="view-head search-head">
        <div class="view-head__text">
          <div class="eyebrow">Búsqueda</div>
          <h1 class="view-title">${hasQuery
            ? `Resultados para <span class="search-query">«${esc(state.query)}»</span>`
            : 'Buscar en la biblioteca'}</h1>
          <p class="view-sub">${hasQuery
            ? `${results.length} ${results.length === 1 ? 'coincidencia' : 'coincidencias'} · ${esc(SCOPE_LABELS[state.searchScope])}`
            : 'Contenido completo, títulos, autores y etiquetas.'}</p>
        </div>
        <div class="view-actions">
          <div class="search-scope">${icon('shieldCheck', 'icon--sm')} Solo en este equipo</div>
        </div>
      </div>

      ${hasQuery ? `
        <div class="filters" role="group" aria-label="Ámbito de búsqueda">
          ${chips}
          <span class="filters__spacer"></span>
          ${state.query ? `<button class="filters__clear" data-act="clear-search">Limpiar búsqueda</button>` : ''}
        </div>

        ${results.length ? `
          <div class="search-layout">
            <div class="results" role="list">
              ${results.map(searchResultHTML).join('')}
            </div>
            ${searchPreviewHTML(active)}
          </div>`
          : emptyState({
              iconName: 'search', title: 'Sin coincidencias',
              copy: `No hay documentos que coincidan con «${esc(state.query)}» en ${SCOPE_LABELS[state.searchScope].toLowerCase()}. Prueba con menos palabras o cambia el ámbito.`,
              actions: `<button class="btn" data-act="set-scope" data-scope="todo">Buscar en todo</button><button class="btn" data-act="clear-search">Limpiar</button>`
            })
        }`
      : searchLanding()}
    </div>`;
  }

  /* ------------------------------------------------------------------ */
  /* 11. Panel de detalles                                              */
  /* ------------------------------------------------------------------ */
  function detailsMeta(doc) {
    return [
      ['Autor', doc.author],
      ['Tipo', kindFor(doc).label],
      ['Páginas', fmtNum(doc.pages)],
      ['Tamaño', fmtBytes(doc.bytes)],
      ['Modificado', fmtDate(doc.modified)],
      ['Añadido', fmtDate(doc.added)],
      ['Estado', statusFor(doc).label]
    ].map(([k, v]) => `<div class="meta-item"><span class="meta-label">${k}</span><span class="meta-value">${esc(v)}</span></div>`).join('');
  }

  function detailsNote(doc) {
    if (doc.status === 'failed') {
      return `<div class="details-note danger"><b>No se pudo leer el archivo</b>
        El PDF está dañado o protegido. Puedes reintentar la extracción o abrirlo con otro programa.
        <div style="margin-top:8px;display:flex;gap:6px"><button class="btn btn--sm" data-act="retry-doc" data-id="${doc.id}">Reintentar</button><button class="btn btn--sm" data-act="open-external" data-id="${doc.id}">Abrir externo</button></div>
      </div>`;
    }
    if (doc.status === 'missing') {
      return `<div class="details-note danger"><b>Archivo no encontrado</b>
        La última ubicación conocida no existe. Es posible que el archivo se haya movido o eliminado fuera de Woffices.
        <div style="margin-top:8px;display:flex;gap:6px"><button class="btn btn--sm" data-act="locate-doc" data-id="${doc.id}">Localizar…</button><button class="btn btn--sm" data-act="reconcile">Reconciliar</button></div>
      </div>`;
    }
    if (doc.status === 'notext') {
      return `<div class="details-note"><b>Sin texto reconocible</b>
        El PDF parece un escaneo sin capa de texto. Se puede abrir y leer, pero el OCR no está incluido en el MVP.</div>`;
    }
    if (doc.status === 'indexing') {
      const pct = Math.round((doc.jobProgress || 0.42) * 100);
      return `<div class="details-note"><b>Extrayendo texto · ${pct} %</b>
        <div class="progress" style="margin-top:6px"><span style="width:${pct}%"></span></div>
        Podrás buscar dentro del documento al terminar.</div>`;
    }
    if (doc.duplicateOf) {
      const orig = docById(doc.duplicateOf);
      return `<div class="details-note success"><b>Copia agrupada</b>
        El contenido coincide con «${esc(orig ? orig.title : 'otro documento')}». Se oculta de la biblioteca para no duplicar resultados.</div>`;
    }
    if (doc.progress) {
      const page = readingPage(doc);
      return `<div class="details-section">
        <h3>Lectura</h3>
        <div class="reading-box">
          <div class="reading-box__top"><span>Página <b>${fmtNum(page)}</b> de ${fmtNum(doc.pages)}</span><b>${Math.round(doc.progress * 100)} %</b></div>
          <div class="progress"><span style="width:${Math.round(doc.progress * 100)}%"></span></div>
        </div>
      </div>`;
    }
    return '';
  }

  function detailsTags(doc) {
    const tags = doc.tags.map(t =>
      `<span class="tag"><span class="tag-dot" style="--tag:${tintCSS(TAG_COLORS[t] || 'arena')}"></span>${esc(t)}
        <button class="tag__x" data-act="remove-tag" data-id="${doc.id}" data-tag="${esc(t)}" aria-label="Quitar etiqueta ${esc(t)}">${icon('x', 'icon--sm')}</button>
      </span>`).join('');
    return `<div class="details-tags">${tags}<button class="tag tag--add" data-act="add-tag" data-id="${doc.id}">${icon('plus', 'icon--sm')}Etiqueta</button></div>`;
  }

  function detailsSingle(doc) {
    const primaryLabel = doc.status === 'missing' ? 'Localizar archivo'
      : doc.status === 'failed' ? 'Reintentar lectura' : 'Abrir';
    const primaryAct = doc.status === 'missing' ? 'locate-doc'
      : doc.status === 'failed' ? 'retry-doc' : 'open-reader';
    return `<div class="details__body">
      <div class="details__cover">${coverHTML(doc)}</div>
      <div class="details__title">${esc(doc.title)}</div>
      <div class="details__sub">${esc(doc.author)} · ${yearOf(doc)}</div>
      <div class="details__actions">
        <button class="btn btn--primary" data-act="${primaryAct}" data-id="${doc.id}">${icon(doc.status === 'missing' ? 'search' : 'bookOpen')}${primaryLabel}</button>
        <button class="btn" data-act="menu-doc" data-id="${doc.id}" aria-haspopup="menu" aria-label="Más acciones">${icon('more')}</button>
      </div>
      <div class="meta-grid">${detailsMeta(doc)}</div>
      <div class="path-box">
        ${icon('hardDrive', 'icon--sm')}
        <code title="${esc(doc.path)}">${esc(doc.path)}</code>
        <button class="icon-btn icon-btn--sm" data-act="copy-path" data-id="${doc.id}" aria-label="Copiar ruta">${icon('copy', 'icon--sm')}</button>
      </div>
      ${detailsNote(doc)}
      <div class="details-section">
        <h3>Etiquetas</h3>
        ${detailsTags(doc)}
      </div>
      <div class="details-foot">
        <button class="btn btn--wide" data-act="open-folder" data-id="${doc.id}">${icon('folder')}Mostrar en el Explorador</button>
        <button class="btn btn--wide" data-act="toggle-fav" data-id="${doc.id}">${starIcon(doc.favorite)}${doc.favorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}</button>
        <button class="danger-link" data-act="forget-doc" data-id="${doc.id}">Quitar de la biblioteca (no borra el archivo)</button>
      </div>
    </div>`;
  }

  function detailsBulk(ids) {
    const docs = ids.map(docById).filter(Boolean);
    const pages = docs.reduce((n, d) => n + d.pages, 0);
    const bytes = docs.reduce((n, d) => n + d.bytes, 0);
    const stack = docs.slice(0, 3).map(d => `<div class="cover cover--mini" style="--tint-paper:${tintFor(d).paper};--tint-spine:${tintFor(d).spine};--tint-mark:${tintFor(d).mark}">
      <div class="cover__mat"><div class="page-mini">${pageMini(d, templateFor(d))}</div></div></div>`).join('');
    return `<div class="details__body">
      <div class="bulk-stack">${stack}</div>
      <div class="details__title" style="text-align:center">${docs.length} documentos</div>
      <div class="details__sub" style="text-align:center">${fmtNum(pages)} páginas · ${fmtBytes(bytes)}</div>
      <div class="details__actions">
        <button class="btn btn--primary" data-act="open-first" data-id="${docs[0].id}">${icon('bookOpen')}Abrir el primero</button>
        <button class="btn" data-act="clear-selection">Quitar selección</button>
      </div>
      <div class="details-section">
        <h3>Selección</h3>
        <div class="bulk-list">
          ${docs.map(d => `<div>${esc(d.title)} <span>· ${fmtNum(d.pages)} pág.</span></div>`).join('')}
        </div>
      </div>
      <div class="details-section">
        <h3>Añadir etiqueta a todos</h3>
        <div class="tag-picker">
          ${['revisar', 'archivo', 'importante', '2026'].map(t => `<button class="tag" data-act="bulk-tag" data-tag="${t}">${icon('plus', 'icon--sm')}${t}</button>`).join('')}
        </div>
      </div>
      <div class="details-foot">
        <button class="btn btn--wide" data-act="bulk-fav">${starIcon(false)}Añadir a favoritos</button>
        <button class="danger-link" data-act="bulk-forget">Quitar de la biblioteca (no borra los archivos)</button>
      </div>
    </div>`;
  }

  function renderDetails() {
    const root = $('#details-root');
    if (!state.detailsOpen) { root.innerHTML = ''; return; }
    const ids = state.selection.length > 1 ? state.selection : (state.detailsId ? [state.detailsId] : []);
    const doc = ids.length === 1 ? docById(ids[0]) : null;
    if (!ids.length || (ids.length === 1 && !doc)) { root.innerHTML = ''; return; }
    const body = doc ? detailsSingle(doc) : detailsBulk(ids);
    root.innerHTML = `<div class="details-scrim" data-act="close-details"></div>
      <aside class="details" role="dialog" aria-modal="false" aria-label="Detalles del documento">
        <div class="details__head">
          <span class="eyebrow">${doc ? 'Detalles' : 'Selección'}</span>
          <button class="icon-btn" data-act="close-details" aria-label="Cerrar detalles">${icon('x')}</button>
        </div>
        ${body}
      </aside>`;
  }

  /* ------------------------------------------------------------------ */
  /* 12. Lector                                                         */
  /* ------------------------------------------------------------------ */
  const READER_THEMES = [
    { id: 'claro', label: 'Papel claro', swatch: '#f4efe4' },
    { id: 'sepia', label: 'Sepia', swatch: '#e9d8b4' },
    { id: 'oscuro', label: 'Hoja oscura', swatch: '#22252b' }
  ];

  function readerDoc() {
    const doc = docById(state.readerId) || DOCS[0];
    state.readerId = doc.id;
    return doc;
  }

  function outlineFor(doc) {
    const k = READER_KIND[doc.kind] || READER_KIND.informe;
    const total = doc.pages;
    const items = [
      { label: 'Portada', page: 1 },
      { label: k.h2a, page: 2 },
      { label: k.h2b, page: Math.max(3, Math.round(total * 0.28)) },
      { label: 'Desarrollo', page: Math.max(4, Math.round(total * 0.5)) },
      { label: 'Conclusiones', page: Math.max(5, Math.round(total * 0.82)) },
      { label: 'Anexos', page: Math.max(6, total - 2) }
    ];
    return items.filter((it, i) => i === 0 || it.page <= total);
  }

  function readerBarHTML(doc) {
    const total = doc.pages;
    const page = state.readerPage;
    const theme = READER_THEMES.find(t => t.id === state.readerTheme) || READER_THEMES[0];
    return `<div class="reader-bar">
      <div class="rb-left">
        <button class="rb-back" data-act="close-reader" aria-label="Volver a la biblioteca (Esc)">${icon('arrowLeft')}</button>
        <div class="rb-title">
          <span class="rb-name">${esc(doc.title)}</span>
          <span class="rb-path">${esc(doc.path)}</span>
        </div>
      </div>
      <div class="rb-center">
        <div class="page-nav" role="group" aria-label="Navegación de páginas">
          <button data-act="prev-page" aria-label="Página anterior" ${page <= 1 ? 'disabled' : ''}>${icon('chevronLeft', 'icon--sm')}</button>
          <span class="page-input">
            <input id="page-input" type="text" inputmode="numeric" value="${page}" aria-label="Ir a la página">
            <span>de ${fmtNum(total)}</span>
          </span>
          <button data-act="next-page" aria-label="Página siguiente" ${page >= total ? 'disabled' : ''}>${icon('chevronRight', 'icon--sm')}</button>
        </div>
        <span class="sample-pill" title="Documento de demostración">Demo</span>
      </div>
      <div class="rb-right">
        <button class="icon-btn${state.readerOutline ? ' is-on' : ''}" data-act="toggle-outline" aria-pressed="${state.readerOutline}" aria-label="Índice del documento (I)" title="Índice (I)">${icon('list')}</button>
        <button class="icon-btn" data-act="open-find" aria-label="Buscar en el documento (Ctrl+F)" title="Buscar en el documento (Ctrl+F)">${icon('search')}</button>
        <button class="icon-btn${state.themePop ? ' is-on' : ''}" data-act="toggle-theme-pop" aria-expanded="${!!state.themePop}" aria-haspopup="menu" aria-label="Tema de la hoja" title="Tema de la hoja">${icon('palette')}</button>
        <div class="zoom" role="group" aria-label="Zoom">
          <button data-act="zoom-out" aria-label="Reducir zoom" ${state.readerZoom <= 0.6 ? 'disabled' : ''}>${icon('zoomOut', 'icon--sm')}</button>
          <span>${Math.round(state.readerZoom * 100)} %</span>
          <button data-act="zoom-in" aria-label="Aumentar zoom" ${state.readerZoom >= 2 ? 'disabled' : ''}>${icon('zoomIn', 'icon--sm')}</button>
        </div>
        <button class="icon-btn" data-act="toggle-immersive" aria-pressed="${!!state.immersive}" aria-label="Modo inmersivo" title="Modo inmersivo">${icon('eye')}</button>
      </div>
    </div>`;
  }

  function themePopHTML() {
    return `<div class="theme-pop" role="menu" aria-label="Tema de la hoja">
      <div class="theme-pop__label">Tema de la hoja</div>
      ${READER_THEMES.map(t => `<button class="theme-choice" role="menuitemradio" aria-checked="${state.readerTheme === t.id}" data-act="set-reader-theme" data-theme="${t.id}">
        <span class="swatch" style="background:${t.swatch}"></span>${t.label}
        <span class="check">${icon('check', 'icon--sm')}</span>
      </button>`).join('')}
    </div>`;
  }

  function findbarHTML(doc) {
    const count = state.findHits.length;
    const label = state.findQuery ? (count ? `${state.findIndex + 1} de ${count}` : 'Sin resultados') : '';
    return `<div class="findbar" role="search">
      ${icon('search', 'icon--sm')}
      <input id="find-input" type="search" placeholder="Buscar en el documento…" value="${esc(state.findQuery)}"
        aria-label="Buscar en el documento" data-role="find-input" autocomplete="off">
      <span class="findbar__count">${label}</span>
      <button data-act="find-prev" aria-label="Coincidencia anterior" ${count ? '' : 'disabled'}>${icon('chevronUp', 'icon--sm')}</button>
      <button data-act="find-next" aria-label="Coincidencia siguiente" ${count ? '' : 'disabled'}>${icon('chevronDown', 'icon--sm')}</button>
      <button data-act="close-find" aria-label="Cerrar búsqueda">${icon('x', 'icon--sm')}</button>
    </div>`;
  }

  function outlineHTML(doc) {
    const items = outlineFor(doc);
    return `<aside class="outline" aria-label="Índice del documento">
      <div class="outline__head">
        <h2>Índice</h2>
        <button class="icon-btn icon-btn--sm" data-act="toggle-outline" aria-label="Cerrar índice">${icon('x', 'icon--sm')}</button>
      </div>
      <div class="outline__body">
        ${items.map((it, i) => `<button class="outline__item${i === 0 && state.readerPage === 1 ? ' is-active' : ''}" data-act="go-page" data-page="${it.page}">
          <span>${esc(it.label)}</span><em>${fmtNum(it.page)}</em>
        </button>`).join('')}
      </div>
      <div class="outline__foot">
        <b>Documento de demostración</b>
        El índice real se obtiene de los marcadores del PDF y de la estructura detectada.
      </div>
    </aside>`;
  }

  function sheetBody(doc, page) {
    const k = READER_KIND[doc.kind] || READER_KIND.informe;
    const kind = kindFor(doc);
    const isFirst = page === 1;
    const head = `<div class="sheet__head"><span>${esc(kind.label)} · ${yearOf(doc)}</span><span>${esc(doc.author)}</span></div>`;
    const foot = `<div class="sheet__foot"><span>${esc(doc.title)}</span><span>${fmtNum(page)} / ${fmtNum(doc.pages)}</span></div>`;

    if (doc.kind === 'plano') {
      return `<div class="map-head"><span>${esc(kind.kicker)} · Hoja 08</span><span>Escala 1:25.000 · 2026</span></div>
        <div class="map-canvas">
          <div class="map-titleblock"><b>${esc(doc.title.split(':')[0])}</b>${esc(doc.author)}<br>Curvas de nivel equidistantes 10 m<br>Proyección UTM · Zona 30T</div>
          <div class="map-legend"><i></i>Falla principal<br><i style="background:var(--pg-muted)"></i>Contacto litológico<br><i style="background:transparent;border-top:1px dashed var(--pg-muted)"></i>Zona de alteración</div>
        </div>`;
    }

    if (isFirst) {
      const deck = doc.kind === 'novela' ? k.p2.split('. ')[0] + '.' : doc.excerpt;
      return `${head}
        <div class="sheet__kicker">${esc(kind.kicker)}</div>
        <h1 class="sheet__title${doc.title.length > 34 ? ' sheet__title--long' : ''}">${esc(doc.title)}</h1>
        <p class="sheet__deck">${esc(deck)}</p>
        <div class="sheet__meta"><span>${esc(doc.author)}</span><span>${fmtNum(doc.pages)} páginas · ${fmtBytes(doc.bytes)}</span></div>
        <div class="sheet__note"><b>Documento de demostración.</b> La aplicación final mostrará la página real renderizada con PDFium, no una reconstrucción tipográfica.</div>
        ${doc.kind === 'factura' ? `<table class="sheet__table">
          <tr><td>Dirección de arte</td><td>420,00 €</td></tr>
          <tr><td>Maquetación editorial</td><td>380,00 €</td></tr>
          <tr><td>Preparación para imprenta</td><td>224,79 €</td></tr>
          <tr><td>Total con IVA</td><td>1.240,00 €</td></tr>
        </table>` : ''}
        ${doc.kind === 'academico' ? `<div class="sheet__keywords"><b>Palabras clave:</b> memoria de trabajo, sintaxis, comprensión, adultos jóvenes.</div>` : ''}
        ${foot}`;
    }

    let body = `<h2 class="sheet__h2">${esc(page === 2 ? k.h2a : k.h2b)}</h2>
      <p class="sheet__p">${esc(k.p2)}</p>
      <p class="sheet__p">${esc(k.p3)}</p>
      <blockquote class="sheet__pull">${esc(k.pull)}</blockquote>
      <p class="sheet__p">${esc(k.p4)}</p>`;

    if (doc.kind === 'contrato') {
      body += `<div class="sheet__sign"><div>La parte arrendadora</div><div>La parte arrendataria</div></div>`;
    }
    if (doc.kind === 'factura') {
      body += `<table class="sheet__table">
        <tr><td>Subtotal</td><td>1.024,79 €</td></tr>
        <tr><td>IVA 21 %</td><td>215,21 €</td></tr>
        <tr><td>Total</td><td>1.240,00 €</td></tr>
      </table>`;
    }
    return `${head}${body}<div class="sheet__note"><b>Nota.</b> ${esc(k.note)}</div>${foot}`;
  }

  function sheetHTML(doc, page) {
    return `<article class="sheet${doc.kind === 'plano' ? ' sheet--map' : ''}" data-page="${page}" data-page-theme="${state.readerTheme}" aria-label="Página ${page}">
      ${sheetBody(doc, page)}
    </article>`;
  }

  function readerUnavailable(doc) {
    const missing = doc.status === 'missing';
    const failed = doc.status === 'failed';
    return `<div class="reader">
      <div class="reader-bar">
        <div class="rb-left">
          <button class="rb-back" data-act="close-reader" aria-label="Volver a la biblioteca">${icon('arrowLeft')}</button>
          <div class="rb-title"><span class="rb-name">${esc(doc.title)}</span><span class="rb-path">${esc(doc.path)}</span></div>
        </div>
        <div class="rb-center"></div>
        <div class="rb-right"><span class="sample-pill">Demo</span></div>
      </div>
      <div class="reader-state">
        <div class="reader-state__icon${missing || failed ? ' danger' : ''}">${icon(missing ? 'alertCircle' : 'fileWarning')}</div>
        <h2>${missing ? 'El archivo ya no está en su ubicación' : 'No se pudo leer este documento'}</h2>
        <p>${missing
          ? 'Woffices referencia los PDF donde viven; si se mueven o eliminan, el documento deja de estar disponible. Puedes localizarlo de nuevo o quitarlo de la biblioteca.'
          : 'El archivo está dañado o protegido con contraseña. Puedes reintentar la lectura o abrirlo con otro programa.'}</p>
        <div class="reader-state__actions">
          <button class="btn btn--primary" data-act="${missing ? 'locate-doc' : 'retry-doc'}" data-id="${doc.id}">${icon(missing ? 'search' : 'refresh')}${missing ? 'Localizar archivo' : 'Reintentar'}</button>
          <button class="btn" data-act="open-external" data-id="${doc.id}">${icon('monitor')}Abrir con otra aplicación</button>
          <button class="btn btn--ghost" data-act="close-reader">${icon('arrowLeft')}Volver</button>
        </div>
      </div>
    </div>`;
  }

  function renderReader() {
    const doc = readerDoc();
    if (['failed', 'missing'].includes(doc.status)) return readerUnavailable(doc);
    state.readerPage = clamp(state.readerPage, 1, doc.pages);
    const page = state.readerPage;
    const pages = [page];
    if (page < doc.pages) pages.push(page + 1);

    const note = doc.status === 'notext'
      ? `<div class="proto-note">${icon('image')} Este PDF es un escaneo sin capa de texto: se muestra la página, pero la búsqueda no encontrará palabras en su interior.</div>` : '';
    const demoNote = `<div class="proto-note">${icon('info')} Facsímil de diseño. En la aplicación real esta página la renderiza PDFium a partir del archivo original.</div>`;

    return `<div class="reader${state.readerOutline ? ' has-outline' : ''}${state.immersive ? ' is-immersed' : ''}">
      <div class="reader-progress"><span style="width:${(page / doc.pages) * 100}%"></span></div>
      ${readerBarHTML(doc)}
      ${state.findOpen ? findbarHTML(doc) : ''}
      ${state.themePop ? themePopHTML() : ''}
      <div class="reader-body">
        <div class="reader-scroll" id="reader-scroll" tabindex="-1">
          <div class="reader-stage">
            ${note}
            ${pages.map(p => sheetHTML(doc, p)).join('')}
            ${demoNote}
          </div>
        </div>
        ${state.readerOutline ? outlineHTML(doc) : ''}
      </div>
      <div class="page-pill"><span>pág. <b>${fmtNum(page)}</b> de ${fmtNum(doc.pages)}</span><span>·</span><span>${Math.round((page / doc.pages) * 100)} %</span></div>
    </div>`;
  }

  /* ------------------------------------------------------------------ */
  /* 13. Primera ejecución                                              */
  /* ------------------------------------------------------------------ */
  const OB_FOLDERS = [
    { id: 'documentos', name: 'Documentos', path: 'C:\\Users\\Marta\\Documentos', count: 286 },
    { id: 'escritorio', name: 'Escritorio', path: 'C:\\Users\\Marta\\Escritorio', count: 34 },
    { id: 'descargas', name: 'Descargas', path: 'C:\\Users\\Marta\\Descargas', count: 57 },
    { id: 'trabajo', name: 'Trabajo (OneDrive)', path: 'C:\\Users\\Marta\\OneDrive\\Trabajo', count: 121 }
  ];

  function obStepDots() {
    const steps = ['Carpetas', 'Indexación', 'Listo'];
    return `<div class="ob-steps" aria-label="Paso ${state.onboardingStep + 1} de 3">
      ${steps.map((label, i) => {
        const cls = i === state.onboardingStep ? ' is-active' : (i < state.onboardingStep ? ' is-done' : '');
        return `${i ? '<span class="ob-step__line"></span>' : ''}
          <span class="ob-step${cls}"><span class="ob-step__num">${i < state.onboardingStep ? '✓' : i + 1}</span>${label}</span>`;
      }).join('')}
    </div>`;
  }

  function obFoldersStep() {
    const selected = OB_FOLDERS.filter(f => state.onboardingFolders.has(f.id));
    const total = selected.reduce((n, f) => n + f.count, 0);
    return `<div class="ob-content">
      <h2>¿Dónde están tus documentos?</h2>
      <p>Woffices indexa los PDF que ya tienes, sin moverlos ni copiarlos. Elige las carpetas que quieres vigilar; puedes cambiarlas cuando quieras.</p>
      <div class="ob-folders">
        ${OB_FOLDERS.map(f => `<button class="folder-row" role="checkbox" aria-checked="${state.onboardingFolders.has(f.id)}" data-act="ob-folder" data-folder="${f.id}">
          <span class="check">${icon('check')}</span>
          ${icon('folder')}
          <span class="folder-row__text">
            <span class="folder-row__name">${esc(f.name)}</span>
            <span class="folder-row__path">${esc(f.path)}</span>
          </span>
          <span class="folder-row__count">${fmtNum(f.count)} PDF</span>
        </button>`).join('')}
        <button class="folder-add" data-act="ob-add-folder">${icon('folderPlus')}Añadir otra carpeta…</button>
      </div>
      <div class="ob-summary">${icon('fileText', 'icon--sm')}<span><b>${fmtNum(total)} documentos</b> en ${selected.length} ${selected.length === 1 ? 'carpeta' : 'carpetas'} · se excluyen carpetas del sistema y archivos temporales</span></div>
      <div class="ob-note">${icon('shieldCheck')}<span>Todo el análisis ocurre en tu equipo. No hay cuenta, no hay nube y no se envía ningún dato.</span></div>
      <div class="ob-actions">
        <button class="btn btn--ghost" data-act="ob-skip">Configurar más tarde</button>
        <span class="right"></span>
        <button class="btn btn--primary" data-act="ob-scan" ${selected.length ? '' : 'disabled'}>${icon('play')}Escanear ${fmtNum(total)} PDF</button>
      </div>
    </div>`;
  }

  function obScanStep() {
    const p = state.onboardingProgress;
    const tasks = [
      { label: 'Buscando archivos PDF', at: 8 },
      { label: 'Leyendo metadatos y fechas', at: 30 },
      { label: 'Extrayendo texto para el índice', at: 62 },
      { label: 'Preparando miniaturas de portada', at: 92 }
    ];
    return `<div class="ob-content">
      <h2>Preparando la biblioteca</h2>
      <p>Estamos leyendo los metadatos y el texto de cada PDF. Puedes seguir usando el equipo: la indexación continúa en segundo plano.</p>
      <div class="scan">
        <div class="scan-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(p)}"><span style="width:${p}%"></span></div>
        <div class="scan-percent"><span>${p >= 100 ? 'Indexación completada' : 'Extrayendo texto…'}</span><span>${Math.round(p)} %</span></div>
      </div>
      <div class="scan-tasks">
        ${tasks.map(t => {
          const done = p >= t.at;
          const active = !done && p >= (t.at === 8 ? 0 : t.at - 30);
          return `<div class="scan-task${done ? ' is-done' : ''}${active ? ' is-active' : ''}">
            <span class="tick">${done ? icon('check') : (active ? icon('refresh') : '')}</span>${esc(t.label)}
          </div>`;
        }).join('')}
      </div>
      <div class="ob-actions">
        <button class="btn btn--ghost" data-act="ob-skip">Omitir animación</button>
        <span class="right"></span>
        <button class="btn btn--primary" data-act="ob-finish" ${p < 100 ? 'disabled' : ''}>Ver resultados</button>
      </div>
    </div>`;
  }

  function obDoneStep() {
    const total = OB_FOLDERS.filter(f => state.onboardingFolders.has(f.id))
      .reduce((n, f) => n + f.count, 0) || 286;
    const pages = Math.round(total * 43.6);
    const gb = (total * 8.6 / 1024).toFixed(1).replace('.', ',');
    return `<div class="ob-content">
      <div class="ob-success-mark">${icon('check', 'icon--lg')}</div>
      <h2>Tu biblioteca está lista</h2>
      <p>Hemos indexado ${fmtNum(total)} documentos y ${fmtNum(pages)} páginas. Ya puedes buscar por contenido, abrir un PDF y seguir donde lo dejaste.</p>
      <div class="ob-stats">
        <div class="stat"><b>${fmtNum(total)}</b><span>documentos indexados</span></div>
        <div class="stat"><b>${fmtNum(pages)}</b><span>páginas con texto</span></div>
        <div class="stat"><b>${gb} GB</b><span>referenciados, no copiados</span></div>
      </div>
      <div class="ob-note" style="margin-top:18px">${icon('info')}<span>La vista previa y los datos de este recorrido son de demostración. El prototipo no lee archivos reales.</span></div>
      <div class="ob-actions">
        <button class="btn btn--ghost" data-act="ob-restart">Repetir recorrido</button>
        <span class="right"></span>
        <button class="btn btn--primary" data-act="ob-enter">${icon('bookOpen')}Abrir la biblioteca</button>
      </div>
    </div>`;
  }

  function renderOnboarding() {
    const step = state.onboardingStep;
    const content = step === 0 ? obFoldersStep() : step === 1 ? obScanStep() : obDoneStep();
    const asideCover = ['d01', 'd06', 'd13'].map(id => coverHTML(docById(id), { mini: true })).join('');
    return `<div class="onboarding">
      <button class="ob-skip" data-act="ob-skip">Saltar introducción</button>
      <div class="onboarding-card">
        <aside class="ob-aside">
          <div class="ob-brand">
            <span class="brand__mark">${brandMark()}</span>
            <span class="brand__text"><span class="brand__name">Woffices</span><span class="brand__tag">Documentos</span></span>
          </div>
          <h1 class="ob-title">Tu biblioteca documental, en calma.</h1>
          <p class="ob-copy">Encuentra cualquier PDF por su contenido en milisegundos. Sin cuenta, sin nube, sin suscripción.</p>
          <div class="ob-features">
            <div class="ob-feature">${icon('search')}<div><b>Búsqueda local</b><span>Índice en tu disco, respuestas al instante.</span></div></div>
            <div class="ob-feature">${icon('bookOpen')}<div><b>Lector continuo</b><span>Páginas reales, temas de hoja y zoom.</span></div></div>
            <div class="ob-feature">${icon('shieldCheck')}<div><b>Privado por diseño</b><span>Sin telemetría. Tus archivos no se mueven.</span></div></div>
          </div>
          <div class="ob-stack">${asideCover}</div>
        </aside>
        <div class="ob-main">
          ${obStepDots()}
          ${content}
        </div>
      </div>
    </div>`;
  }

  /* ------------------------------------------------------------------ */
  /* 14. Ajustes                                                        */
  /* ------------------------------------------------------------------ */
  function flags() {
    if (!state.flags) state.flags = store.get('flags', {});
    return state.flags;
  }
  function flag(key, fallback = true) {
    const f = flags();
    return key in f ? f[key] : fallback;
  }
  function setFlag(key, value) {
    state.flags = { ...flags(), [key]: value };
    store.set('flags', state.flags);
  }

  function setRow(label, desc, control) {
    return `<div class="set-row">
      <div class="set-row__label"><b>${esc(label)}</b><span>${desc}</span></div>
      <div class="set-row__control">${control}</div>
    </div>`;
  }

  function switchEl(checked, act, data = '') {
    return `<button class="switch" role="switch" aria-checked="${checked}" data-act="${act}" ${data}></button>`;
  }

  function segmented(act, current, options) {
    return `<div class="segmented" role="group">
      ${options.map(([value, label]) => `<button data-act="${act}" data-value="${value}" aria-pressed="${current === value}">${esc(label)}</button>`).join('')}
    </div>`;
  }

  const SETTINGS_NAV = [
    ['apariencia', 'Apariencia', 'palette'],
    ['biblioteca', 'Biblioteca', 'layers'],
    ['lector', 'Lector', 'bookOpen'],
    ['indice', 'Índice', 'refresh'],
    ['atajos', 'Atajos', 'keyboard'],
    ['acerca', 'Acerca de', 'info']
  ];

  function settingsApariencia() {
    return `<div class="set-section">
      <h2>Apariencia</h2>
      <p>Una sola paleta, un solo acento. El tema oscuro está calibrado para reducir el deslumbramiento en sesiones largas.</p>
      <div class="set-card">
        ${setRow('Tema de la interfaz', 'Claro, oscuro o el que use Windows.', segmented('set-theme', state.themeMode, [['light', 'Claro'], ['dark', 'Oscuro'], ['system', 'Sistema']]))}
        ${setRow('Densidad', 'La densidad compacta reduce el espacio entre elementos.', segmented('set-density', state.density, [['comoda', 'Cómoda'], ['compacta', 'Compacta']]))}
        ${setRow('Reducir movimiento', 'Desactiva animaciones y desplazamiento suave.', switchEl(state.reduceMotion, 'toggle-reduce-motion'))}
      </div>
      <div class="set-card">
        ${setRow('Tema de la hoja', 'Color de fondo del documento en el lector.',
          `<label class="select-wrap">${icon('chevronDown')}<select class="select" data-role="reader-theme-setting">
            ${READER_THEMES.map(t => `<option value="${t.id}"${state.readerTheme === t.id ? ' selected' : ''}>${t.label}</option>`).join('')}
          </select></label>`)}
        ${setRow('Zoom inicial', 'Cómo se abre un documento por primera vez.',
          `<label class="select-wrap">${icon('chevronDown')}<select class="select" data-role="zoom-setting">
            <option>Ajustar al ancho</option><option>100 %</option><option>125 %</option><option>150 %</option>
          </select></label>`)}
      </div>
      <p class="set-hint">El color de la interfaz y el de la hoja son independientes. Puedes leer en sepia con la aplicación en oscuro.</p>
    </div>`;
  }

  function settingsBiblioteca() {
    return `<div class="set-section">
      <h2>Biblioteca</h2>
      <p>Woffices guarda referencias a tus PDF, no copias. Si un archivo cambia de sitio, se marca como faltante hasta que lo localices.</p>
      <div class="set-card">
        <div class="root-row">
          ${icon('folder')}
          <div class="root-row__text"><div class="root-row__path">C:\\Users\\Marta\\Documentos</div><div class="root-row__meta">286 PDF · incluida</div></div>
          <button class="icon-btn icon-btn--sm" data-act="toast" data-toast="root-remove" aria-label="Quitar carpeta">${icon('x', 'icon--sm')}</button>
        </div>
        <div class="root-row">
          ${icon('folder')}
          <div class="root-row__text"><div class="root-row__path">C:\\Users\\Marta\\OneDrive\\Trabajo</div><div class="root-row__meta">121 PDF · incluida</div></div>
          <button class="icon-btn icon-btn--sm" data-act="toast" data-toast="root-remove" aria-label="Quitar carpeta">${icon('x', 'icon--sm')}</button>
        </div>
        <div class="set-actions">
          <button class="btn btn--sm" data-act="import">${icon('folderPlus')}Añadir carpeta</button>
          <span class="right"></span>
          <button class="btn btn--sm" data-act="reconcile">${icon('refresh')}Reconciliar</button>
        </div>
      </div>
      <div class="set-card">
        ${setRow('Incluir subcarpetas', 'Analiza también todo lo que haya dentro de cada carpeta.', switchEl(flag('subfolders'), 'toggle-flag', 'data-flag="subfolders"'))}
        ${setRow('Vigilar cambios', 'Detecta PDF nuevos, movidos o eliminados mientras la app está abierta.', switchEl(flag('watch'), 'toggle-flag', 'data-flag="watch"'))}
        ${setRow('Agrupar copias', 'Oculta documentos idénticos y conserva una sola entrada.', switchEl(!state.showDuplicates, 'toggle-dupes-setting'))}
      </div>
      <div class="set-card">
        <div class="details-section" style="margin:0;padding:14px 16px 0"><h3>Exclusiones</h3></div>
        <div class="exclusion-list">
          ${['node_modules', '.git', '$RECYCLE.BIN', 'Windows', 'AppData'].map(x => `<span class="tag">${esc(x)}<button class="tag__x" data-act="toast" data-toast="excl" aria-label="Quitar exclusión">${icon('x', 'icon--sm')}</button></span>`).join('')}
          <button class="tag tag--add" data-act="toast" data-toast="excl-add">${icon('plus', 'icon--sm')}Añadir</button>
        </div>
      </div>
    </div>`;
  }

  function settingsLector() {
    return `<div class="set-section">
      <h2>Lector</h2>
      <p>El lector muestra las páginas reales del PDF con render progresivo. El texto se puede seleccionar y buscar sin salir del documento.</p>
      <div class="set-card">
        ${setRow('Desplazamiento continuo', 'Pasa de una página a la siguiente sin saltos.', switchEl(flag('continuous'), 'toggle-flag', 'data-flag="continuous"'))}
        ${setRow('Recordar la posición', 'Vuelve a la última página leída al reabrir un documento.', switchEl(flag('remember'), 'toggle-flag', 'data-flag="remember"'))}
        ${setRow('Ajustar al ancho', 'Escala la página al ancho disponible de la ventana.', switchEl(flag('fitWidth'), 'toggle-flag', 'data-flag="fitWidth"'))}
      </div>
      <div class="set-card">
        ${setRow('Tema de la hoja', 'El documento puede tener su propio color de papel.', segmented('set-reader-theme', state.readerTheme, READER_THEMES.map(t => [t.id, t.label])))}
        ${setRow('Barra del lector', 'Oculta la barra superior mientras lees; reaparece al acercar el cursor.', switchEl(false, 'toast', 'data-toast="immersive"'))}
      </div>
      <p class="set-hint">Atajos del lector: <kbd>Ctrl</kbd> <kbd>+</kbd> / <kbd>−</kbd> para zoom, <kbd>Ctrl</kbd> <kbd>F</kbd> para buscar, <kbd>I</kbd> para el índice y <kbd>Esc</kbd> para volver.</p>
    </div>`;
  }

  function settingsIndice() {
    return `<div class="set-section">
      <h2>Índice</h2>
      <p>El índice guarda el texto de cada página para que la búsqueda sea instantánea. Vive en una base de datos local y se puede reconstruir en cualquier momento.</p>
      <div class="set-card">
        <div class="index-status">
          <div class="index-ring" style="--p:78"><b>78 %</b></div>
          <div class="index-status__text">
            <b>Índice operativo</b>
            <p>1 documento en cola · 9 942 de 12 480 páginas procesadas.</p>
            <div class="index-status__meta"><span>Última pasada: hoy, 09:41</span><span>Base de datos: 82,4 MB</span><span>Tantivy 0.22</span></div>
          </div>
          <button class="btn btn--sm" data-act="reconcile">${icon('refresh')}Reconciliar</button>
        </div>
        <div class="set-actions">
          <button class="btn btn--sm" data-act="toast" data-toast="reindex">Reconstruir índice</button>
          <button class="btn btn--sm" data-act="toast" data-toast="open-index-folder">Abrir carpeta de datos</button>
          <span class="right"></span>
          <span class="set-hint" style="margin:0">El texto no sale del equipo</span>
        </div>
      </div>
      <div class="set-card">
        ${setRow('Indexar al iniciar', 'Procesa los documentos pendientes al abrir la aplicación.', switchEl(flag('indexOnStart'), 'toggle-flag', 'data-flag="indexOnStart"'))}
        ${setRow('Extraer con OCR', 'Reconoce texto en escaneos sin capa de texto. No incluido en el MVP.', switchEl(false, 'toast', 'data-toast="ocr"'))}
        ${setRow('Limpiar índice al salir', 'Borra el texto extraído; los PDF no se tocan.', switchEl(false, 'toast', 'data-toast="wipe"'))}
      </div>
    </div>`;
  }

  function settingsAtajos() {
    const groups = [
      ['General', [
        ['Paleta de comandos', 'Ctrl K'], ['Importar carpeta', 'Ctrl O'], ['Ajustes', 'Ctrl ,'],
        ['Atajos', 'F1'], ['Reconciliar', 'F5'], ['Cerrar diálogo', 'Esc']
      ]],
      ['Biblioteca', [
        ['Abrir documento', 'Enter'], ['Ver detalles', 'Espacio'], ['Cuadrícula / lista', 'Ctrl 1 / Ctrl 2'],
        ['Buscar', 'Ctrl F'], ['Ir a la búsqueda', 'Ctrl K']
      ]],
      ['Lector', [
        ['Página siguiente / anterior', '→ / ←'], ['Desplazar', 'Espacio / Mayús Espacio'],
        ['Buscar en el documento', 'Ctrl F'], ['Índice', 'I'], ['Zoom', 'Ctrl + / − / 0'], ['Volver', 'Esc']
      ]]
    ];
    return `<div class="set-section">
      <h2>Atajos</h2>
      <p>Toda acción tiene atajo y la paleta de comandos cubre el 100 % de la aplicación. Los atajos no cambian entre vistas.</p>
      <div class="set-card" style="padding:6px 16px 10px">
        <table class="shortcut-table">
          ${groups.map(([title, rows]) => `
            <tr><td colspan="2" class="shortcut-group">${esc(title)}</td></tr>
            ${rows.map(([label, keys]) => `<tr><td>${esc(label)}</td><td>${keys.split(' ').map(k => `<kbd>${esc(k)}</kbd>`).join(' ')}</td></tr>`).join('')}
          `).join('')}
        </table>
      </div>
      <p class="set-hint">Los atajos usan la disposición del teclado del sistema. La paleta de comandos permite descubrirlos sin memorizarlos.</p>
    </div>`;
  }

  function settingsAcerca() {
    return `<div class="set-section">
      <h2>Acerca de Woffices Docs</h2>
      <div class="set-card">
        <div class="about-brand">
          <span class="brand__mark">${brandMark()}</span>
          <div><b>Woffices Docs</b><span>Versión 0.1.0 · prototipo de diseño</span></div>
        </div>
        <div class="set-card" style="border:0;border-radius:0">
          ${setRow('Modelo', 'Gratuito, sin cuenta y sin suscripción. Sin nube ni telemetría.', `<span class="badge badge--success"><span class="dot"></span>Local-first</span>`)}
          ${setRow('Plataforma', 'Windows 10 y 11, 64 bits. El MVP no distribuye otras arquitecturas.', `<span class="tag">win-x64</span>`)}
          ${setRow('Tecnología', 'Rust, egui, PDFium y SQLite. Sin Electron ni servicios externos.', `<span class="tag">Rust</span>`)}
        </div>
        <div class="about-links">
          <button data-act="toast" data-toast="license">Licencia</button>
          <button data-act="toast" data-toast="source">Código fuente</button>
          <button data-act="go" data-route="kit">Kit de interfaz</button>
          <button data-act="shortcuts">Atajos</button>
          <button data-act="toast" data-toast="diagnostics">Diagnóstico</button>
        </div>
        <div class="set-note">© 2026 Woffices. Documento de demostración. Las capturas y los nombres de archivo son ficticios.</div>
      </div>
    </div>`;
  }

  const SETTINGS_BODY = {
    apariencia: settingsApariencia, biblioteca: settingsBiblioteca, lector: settingsLector,
    indice: settingsIndice, atajos: settingsAtajos, acerca: settingsAcerca
  };

  function renderSettings() {
    const section = SETTINGS_BODY[state.settingsSection] ? state.settingsSection : 'apariencia';
    return `<div class="settings">
      <div class="view-head">
        <div class="view-head__text">
          <div class="eyebrow">Configuración</div>
          <h1 class="view-title">Ajustes</h1>
          <p class="view-sub">Todo se guarda en tu equipo. Puedes restablecer los valores por defecto cuando quieras.</p>
        </div>
        <div class="view-actions">
          <button class="btn btn--ghost" data-act="toast" data-toast="reset">Restablecer</button>
          <button class="btn" data-act="go" data-route="biblioteca">${icon('arrowLeft')}Biblioteca</button>
        </div>
      </div>
      <div class="settings-grid">
        <nav class="settings-nav" aria-label="Secciones de ajustes">
          ${SETTINGS_NAV.map(([id, label, ic]) => `<button class="${section === id ? 'is-active' : ''}" data-act="set-settings" data-section="${id}" ${section === id ? 'aria-current="page"' : ''}>${icon(ic)}<span>${esc(label)}</span></button>`).join('')}
        </nav>
        <div class="settings-content">${SETTINGS_BODY[section]()}</div>
      </div>
    </div>`;
  }

  /* ------------------------------------------------------------------ */
  /* 15. Kit de interfaz                                                */
  /* ------------------------------------------------------------------ */
  const KIT_TOKENS = [
    ['Canvas', '--bg-canvas'], ['Superficie', '--bg-surface'], ['Tarjeta', '--bg-card'],
    ['Sutil', '--bg-subtle'], ['Hover', '--bg-hover'], ['Borde', '--border-card'],
    ['Texto', '--text-primary'], ['Secundario', '--text-secondary'], ['Muted', '--text-muted'],
    ['Acento', '--accent'], ['Relleno', '--accent-fill'], ['Foco', '--focus'],
    ['Éxito', '--success'], ['Aviso', '--warning'], ['Peligro', '--danger'], ['Papel', '--paper']
  ];

  const KIT_CONTRAST = [
    ['Texto principal / lienzo', '17,53:1', true],
    ['Texto secundario / tarjeta', '8,44:1', true],
    ['Text muted / superficie', '5,74:1', true],
    ['Acento / lienzo', '5,24:1', true],
    ['Blanco / relleno de acento', '5,17:1', true],
    ['Tinta / papel del lector', '13,22:1', true],
    ['Foco / lienzo', '10,70:1', true],
    ['Blanco / acento 500', '3,68:1', false]
  ];

  const KIT_KINDS = [
    ['d01', 'Informe'], ['d02', 'Contrato'], ['d05', 'Manual'], ['d06', 'Académico'],
    ['d09', 'Factura'], ['d13', 'Novela'], ['d16', 'Plano'], ['d14', 'Sin texto']
  ];

  function kitTokens() {
    return `<div class="swatches">
      ${KIT_TOKENS.map(([name, token]) => `<div class="swatch-card">
        <i style="background:var(${token})"></i>
        <div><b>${esc(name)}</b><code>${esc(token)}</code></div>
      </div>`).join('')}
    </div>`;
  }

  function kitContrast() {
    return `<table class="contrast-table">
      <thead><tr><th>Par</th><th>Ratio</th></tr></thead>
      <tbody>${KIT_CONTRAST.map(([pair, ratio, pass]) => `<tr>
        <td>${esc(pair)}</td>
        <td class="${pass ? 'pass' : ''}">${pass ? 'AAA' : 'AA grande'} · ${ratio}</td>
      </tr>`).join('')}</tbody>
    </table>`;
  }

  function kitControls() {
    return `<div class="control-stack">
      <div class="control-row">
        <button class="btn btn--primary">${icon('plus')}Acción primaria</button>
        <button class="btn">Secundaria</button>
        <button class="btn btn--ghost">Fantasma</button>
        <button class="btn btn--danger">${icon('trash')}Peligro</button>
      </div>
      <div class="control-row">
        <span class="badge badge--success"><span class="dot"></span>Indexado</span>
        <span class="badge badge--warning"><span class="dot"></span>Extrayendo</span>
        <span class="badge badge--danger"><span class="dot"></span>No se pudo leer</span>
        <span class="badge badge--accent">3 en cola</span>
      </div>
      <div class="control-row">
        <span class="tag"><span class="tag-dot" style="--tag:#a97b3f"></span>informes</span>
        <span class="tag"><span class="tag-dot" style="--tag:#5a7892"></span>legales</span>
        <span class="tag tag--add">${icon('plus', 'icon--sm')}Etiqueta</span>
      </div>
      <div class="control-row">
        <button class="switch" role="switch" aria-checked="true" aria-label="Ejemplo activado"></button>
        <button class="switch" role="switch" aria-checked="false" aria-label="Ejemplo desactivado"></button>
        <div class="segmented"><button aria-pressed="true">Cuadrícula</button><button aria-pressed="false">Lista</button></div>
      </div>
      <div class="progress" style="max-width:280px"><span style="width:62%"></span></div>
      <div class="control-row">
        <kbd>Ctrl</kbd><kbd>K</kbd><kbd>F1</kbd><kbd>Esc</kbd>
      </div>
    </div>`;
  }

  function kitIcons() {
    const names = ['search', 'plus', 'folder', 'grid', 'list', 'star', 'bookOpen', 'settings', 'keyboard', 'tag', 'refresh', 'fileWarning', 'shieldCheck', 'palette'];
    return `<div class="icon-grid">
      ${names.map(n => `<div class="icon-cell">${icon(n)}${n}</div>`).join('')}
    </div>`;
  }

  function kitStates() {
    return `<div class="state-grid">
      <div class="state-card">
        ${emptyState({ iconName: 'search', title: 'Sin coincidencias', copy: 'Prueba con menos palabras o cambia el ámbito de búsqueda.' })}
      </div>
      <div class="state-card">
        <div class="skeleton-card">
          <div class="skeleton skeleton--cover"></div>
          <div class="skeleton skeleton--line"></div>
          <div class="skeleton skeleton--line short"></div>
        </div>
        <p class="set-hint" style="text-align:center;margin-top:12px">Esqueleto de carga de la cuadrícula</p>
      </div>
    </div>`;
  }

  function renderKit() {
    return `<div class="kit">
      <div class="view-head">
        <div class="view-head__text">
          <div class="eyebrow">Documentación viva</div>
          <h1 class="view-title">Kit de interfaz</h1>
          <p class="view-sub">Tokens, tipografía, controles y estados que usa este prototipo.</p>
        </div>
        <div class="view-actions">
          <button class="btn" data-act="go" data-route="biblioteca">${icon('arrowLeft')}Volver a la biblioteca</button>
        </div>
      </div>
      <p class="kit-intro">La dirección visual parte de una <strong>sala de lectura editorial</strong>: papel cálido sobre obsidiana, un único acento cobalto y jerarquía por tipografía. Los valores de abajo son los que aplica la hoja de estilos; no hay imágenes ni fuentes externas.</p>

      <section class="kit-section">
        <h2>Color</h2>
        <p>Neutros calibrados en lugar de negro absoluto. El acento se reserva para foco y selección; el relleno de acción usa un tono más profundo para que el texto blanco supere 4,5:1.</p>
        <div class="kit-grid">
          <div class="panel"><h3>Tokens de superficie</h3>${kitTokens()}</div>
          <div class="panel"><h3>Contraste calculado</h3>${kitContrast()}</div>
        </div>
      </section>

      <section class="kit-section">
        <h2>Tipografía</h2>
        <div class="panel">
          <div class="type-spec">
            <div><div class="t-display">La casa de los espejos</div><small>Georgia 31/36 · títulos editoriales</small></div>
            <div><div class="t-title">Informe anual 2025</div><small>Georgia 21/27 · títulos de vista</small></div>
            <div><div class="t-body">La biblioteca muestra documentos, no cromo. La jerarquía se construye con escala y espacio, no con cajas.</div><small>Segoe UI Variable 13/20 · cuerpo</small></div>
            <div><div class="t-caption">Documento fiscal · 2026</div><small>Segoe UI 10/15 · versalitas y etiquetas</small></div>
            <div><div class="t-mono">C:\\Users\\Marta\\Documentos\\informe.pdf</div><small>Cascadia Mono 10/16 · rutas y metadatos</small></div>
          </div>
        </div>
      </section>

      <section class="kit-section">
        <h2>Plantillas de portada</h2>
        <p>Cada tipo documental tiene una plantilla de facsímil distinta. En producción, la portada será la miniatura real de la página 1; esta retícula tipográfica es el fallback mientras no exista caché.</p>
        <div class="template-grid">
          ${KIT_KINDS.map(([id, label]) => `<div><div style="width:100%">${coverHTML(docById(id))}</div><div class="tpl-name">${esc(label)}</div></div>`).join('')}
        </div>
      </section>

      <section class="kit-section">
        <h2>Controles</h2>
        <div class="kit-grid">
          <div class="panel"><h3>Botones, insignias y campos</h3>${kitControls()}</div>
          <div class="panel"><h3>Iconografía</h3>${kitIcons()}</div>
        </div>
      </section>

      <section class="kit-section">
        <h2>Estados</h2>
        <div class="kit-grid">
          <div class="panel panel--flush">${kitStates()}</div>
          <div class="panel">
            <h3>Notas de estado</h3>
            <div class="details-note danger"><b>No se pudo leer el archivo</b>El PDF está dañado o protegido.</div>
            <div class="details-note"><b>Sin texto reconocible</b>Escaneo sin capa de texto; se puede leer, no buscar.</div>
            <div class="details-note success"><b>Copia agrupada</b>El contenido coincide con otro documento.</div>
          </div>
        </div>
      </section>

      <section class="kit-section">
        <h2>Movimiento</h2>
        <div class="panel">
          <table class="motion-table">
            <tr><td>Cambio de tema y hover</td><td>120 ms · cubic-bezier(.2,0,0,1)</td></tr>
            <tr><td>Portada y panel de detalles</td><td>160 ms</td></tr>
            <tr><td>Barra de progreso</td><td>220 ms</td></tr>
            <tr><td>Preferencia de movimiento reducido</td><td>0,001 ms · sin desplazamiento suave</td></tr>
          </table>
          <ul class="kit-list" style="margin-top:14px">
            <li>${icon('check', 'icon--sm')}<span>Ninguna animación supera los 220 ms ni bloquea la entrada.</span></li>
            <li>${icon('check', 'icon--sm')}<span>Todo el estado se comunica también con texto, no solo con color.</span></li>
            <li>${icon('check', 'icon--sm')}<span>El foco visible usa un contraste de 10,7:1 sobre el lienzo.</span></li>
          </ul>
        </div>
      </section>
    </div>`;
  }

  /* ------------------------------------------------------------------ */
  /* 16. Capas: paleta, menús y diálogos                                */
  /* ------------------------------------------------------------------ */
  function commandList() {
    return [
      { id: 'import', label: 'Importar carpeta…', sub: 'Añadir PDF a la biblioteca', icon: 'folderPlus', keys: 'Ctrl O', act: 'import' },
      { id: 'search', label: 'Buscar en la biblioteca', sub: 'Contenido, título, autor o etiqueta', icon: 'search', keys: 'Ctrl K', act: 'focus-search' },
      { id: 'lib', label: 'Ir a la biblioteca', sub: 'Todos los documentos', icon: 'home', act: 'go', data: { route: 'biblioteca' } },
      { id: 'recent', label: 'Documentos recientes', sub: 'Últimos 30 días', icon: 'clock', act: 'filter', data: { filter: 'recientes' } },
      { id: 'fav', label: 'Favoritos', sub: 'Marcados con estrella', icon: 'star', act: 'filter', data: { filter: 'favoritos' } },
      { id: 'set', label: 'Ajustes', sub: 'Apariencia, biblioteca, índice', icon: 'settings', keys: 'Ctrl ,', act: 'go', data: { route: 'ajustes' } },
      { id: 'kit', label: 'Kit de interfaz', sub: 'Tokens y componentes', icon: 'palette', act: 'go', data: { route: 'kit' } },
      { id: 'onb', label: 'Primeros pasos', sub: 'Recorrido de configuración', icon: 'play', act: 'go', data: { route: 'onboarding' } },
      { id: 'theme', label: 'Cambiar tema', sub: 'Claro u oscuro', icon: 'sun', act: 'toggle-theme' },
      { id: 'recon', label: 'Reconciliar biblioteca', sub: 'Comprobar archivos movidos', icon: 'refresh', keys: 'F5', act: 'reconcile' },
      { id: 'help', label: 'Ver atajos de teclado', sub: 'Todas las combinaciones', icon: 'keyboard', keys: 'F1', act: 'shortcuts' },
      { id: 'd01', label: 'Abrir «Informe anual 2025»', sub: 'Fundación Altamar · 128 pág.', icon: 'bookOpen', act: 'open-reader', data: { id: 'd01' } },
      { id: 'd06', label: 'Abrir «Lenguaje y memoria de trabajo»', sub: 'Elena R. Vidal · 214 pág.', icon: 'bookOpen', act: 'open-reader', data: { id: 'd06' } },
      { id: 'd13', label: 'Abrir «La casa de los espejos»', sub: 'Clara Miralles · 288 pág.', icon: 'bookOpen', act: 'open-reader', data: { id: 'd13' } }
    ];
  }

  function paletteItems() {
    const q = norm(state.paletteQuery);
    const cmds = commandList();
    if (!q) return cmds;
    return cmds.filter(c => norm(`${c.label} ${c.sub || ''}`).includes(q));
  }

  function paletteHTML() {
    const items = paletteItems();
    if (state.paletteActive >= items.length) state.paletteActive = 0;
    return `<div class="palette-backdrop" data-act="close-palette">
      <div class="palette" role="dialog" aria-modal="true" aria-label="Paleta de comandos">
        <div class="palette__search">
          ${icon('search')}
          <input id="palette-input" type="text" autocomplete="off" spellcheck="false"
            placeholder="Escribe un comando o busca un documento…" value="${esc(state.paletteQuery)}"
            role="combobox" aria-expanded="true" aria-controls="palette-list" aria-activedescendant="pal-${state.paletteActive}">
          <kbd>Esc</kbd>
        </div>
        <div class="palette__list" id="palette-list" role="listbox">
          ${items.length ? items.map((c, i) => `<button class="palette__item${i === state.paletteActive ? ' is-active' : ''}" id="pal-${i}" role="option" aria-selected="${i === state.paletteActive}" data-act="palette-run" data-index="${i}">
            ${icon(c.icon)}
            <span class="palette__item__text">
              <span class="palette__item__title">${esc(c.label)}</span>
              <span class="palette__item__sub">${esc(c.sub || '')}</span>
            </span>
            ${c.keys ? `<kbd>${esc(c.keys)}</kbd>` : ''}
          </button>`).join('') : `<div class="palette__empty">Sin comandos para «${esc(state.paletteQuery)}»</div>`}
        </div>
        <div class="palette__foot">
          <span><kbd>↑</kbd><kbd>↓</kbd> mover</span>
          <span><kbd>Enter</kbd> ejecutar</span>
          <span class="right">Paleta de comandos</span>
        </div>
      </div>
    </div>`;
  }

  function menuHTML(menu) {
    const doc = docById(menu.id);
    if (!doc) return '';
    const x = clamp(menu.x, 8, window.innerWidth - 232);
    const y = clamp(menu.y, 8, window.innerHeight - 300);
    return `<div class="menu" role="menu" style="left:${x}px;top:${y}px" aria-label="Acciones de ${esc(doc.title)}">
      <div class="menu__label">${esc(doc.title)}</div>
      <button class="menu__item" role="menuitem" data-act="open-reader" data-id="${doc.id}">${icon('bookOpen')}Abrir<span style="margin-left:auto"><kbd>Enter</kbd></span></button>
      <button class="menu__item" role="menuitem" data-act="open-details" data-id="${doc.id}">${icon('info')}Ver detalles</button>
      <div class="menu__sep" role="separator"></div>
      <button class="menu__item" role="menuitem" data-act="toggle-fav" data-id="${doc.id}">${starIcon(doc.favorite)}${doc.favorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}</button>
      <button class="menu__item" role="menuitem" data-act="copy-path" data-id="${doc.id}">${icon('copy')}Copiar ruta</button>
      <button class="menu__item" role="menuitem" data-act="open-folder" data-id="${doc.id}">${icon('folder')}Mostrar en el Explorador</button>
      <button class="menu__item" role="menuitem" data-act="add-tag" data-id="${doc.id}">${icon('tag')}Añadir etiqueta…</button>
      <div class="menu__sep" role="separator"></div>
      <button class="menu__item danger" role="menuitem" data-act="forget-doc" data-id="${doc.id}">${icon('trash')}Quitar de la biblioteca</button>
    </div>`;
  }

  function dialogHTML(kind) {
    if (kind === 'shortcuts') {
      const groups = [
        ['General', [['Paleta de comandos', 'Ctrl K'], ['Importar carpeta', 'Ctrl O'], ['Ajustes', 'Ctrl ,'], ['Reconciliar', 'F5'], ['Atajos', 'F1'], ['Cerrar', 'Esc']]],
        ['Biblioteca', [['Abrir documento', 'Enter'], ['Detalles', 'Espacio'], ['Cuadrícula / lista', 'Ctrl 1 / 2'], ['Selección múltiple', 'Ctrl clic']]],
        ['Lector', [['Página siguiente / anterior', '→ / ←'], ['Desplazar', 'Espacio'], ['Buscar en el documento', 'Ctrl F'], ['Índice', 'I'], ['Zoom', 'Ctrl + / − / 0'], ['Volver', 'Esc']]]
      ];
      return `<div class="modal-backdrop" data-act="close-dialog">
        <div class="modal modal--wide" role="dialog" aria-modal="true" aria-labelledby="dlg-title">
          <div class="modal__head">
            <div><h2 id="dlg-title">Atajos de teclado</h2><p>Toda acción se puede alcanzar sin ratón.</p></div>
            <button class="icon-btn" data-act="close-dialog" aria-label="Cerrar">${icon('x')}</button>
          </div>
          <div class="modal__body">
            <table class="shortcut-table">
              ${groups.map(([title, rows]) => `<tr><td colspan="2" class="shortcut-group">${esc(title)}</td></tr>${rows.map(([l, k]) => `<tr><td>${esc(l)}</td><td>${k.split(' ').map(x => /^[A-Za-z0-9]$/.test(x) ? `<kbd>${esc(x)}</kbd>` : `<span>${esc(x)}</span>`).join(' ')}</td></tr>`).join('')}`).join('')}
            </table>
          </div>
          <div class="modal__foot"><button class="btn btn--primary" data-act="close-dialog">Entendido</button></div>
        </div>
      </div>`;
    }
    return `<div class="modal-backdrop" data-act="close-dialog">
      <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dlg-title">
        <div class="modal__head">
          <div><h2 id="dlg-title">Importar documentos</h2><p>Elige una carpeta o arrastra PDF aquí.</p></div>
          <button class="icon-btn" data-act="close-dialog" aria-label="Cerrar">${icon('x')}</button>
        </div>
        <div class="modal__body">
          <div class="empty" style="padding:26px 12px">
            <div class="empty__icon">${icon('folderPlus')}</div>
            <p style="margin:0">El prototipo no lee archivos reales. En la aplicación final se abrirá el selector de Windows y se añadirán solo referencias.</p>
          </div>
          <div class="field" style="margin-top:8px">
            <span class="field__label">O escribe una ruta</span>
            <input class="input" type="text" placeholder="C:\\Users\\Marta\\Documentos" aria-label="Ruta de la carpeta">
          </div>
        </div>
        <div class="modal__foot">
          <button class="btn btn--ghost" data-act="close-dialog">Cancelar</button>
          <button class="btn btn--primary" data-act="confirm-import">${icon('folder')}Elegir carpeta…</button>
        </div>
      </div>
    </div>`;
  }

  function renderOverlays() {
    let html = '';
    if (state.paletteOpen) html += paletteHTML();
    if (state.menu) html += menuHTML(state.menu);
    if (state.dialog) html += dialogHTML(state.dialog);
    $('#overlay-root').innerHTML = html;
    if (state.paletteOpen) {
      const input = $('#palette-input');
      if (input) { input.focus(); const n = input.value.length; try { input.setSelectionRange(n, n); } catch { /* noop */ } }
    }
  }

  /* Toasts ----------------------------------------------------------- */
  const TOAST_TYPES = {
    'root-remove': ['Carpeta quitada', 'Los documentos ya no se vigilan, pero siguen en el disco.', 'info'],
    'excl': ['Exclusión quitada', 'La carpeta volverá a analizarse en la próxima pasada.', 'info'],
    'excl-add': ['Exclusión añadida', 'Se omitirá en futuras indexaciones.', 'success'],
    'reset': ['Ajustes restablecidos', 'Se han recuperado los valores por defecto del prototipo.', 'success'],
    'license': ['Licencia MIT', 'Woffices Docs es gratuito y de código abierto. Sin cuenta ni telemetría.', 'info'],
    'source': ['Código fuente', 'La aplicación se distribuye como binario Rust para Windows x64.', 'info'],
    'diagnostics': ['Diagnóstico', 'Se ha copiado un informe local. No contiene rutas ni contenido de tus documentos.', 'success'],
    'reindex': ['Reconstrucción programada', 'Se reindexará en segundo plano; puedes seguir trabajando.', 'info'],
    'open-index-folder': ['Carpeta de datos', 'Se abriría %LOCALAPPDATA%\\Woffices\\index en el Explorador.', 'info'],
    'ocr': ['OCR no incluido en el MVP', 'Los escaneos se pueden leer, pero no buscar por texto.', 'warning'],
    'wipe': ['Índice protegido', 'Esta opción requiere confirmación y no está activa en el prototipo.', 'warning'],
    'immersive': ['Modo inmersivo', 'La barra se oculta al leer y reaparece al acercar el cursor.', 'info'],
    'copy-path': ['Ruta copiada', 'La ruta del documento está en el portapapeles.', 'success'],
    'open-folder': ['Mostrar en el Explorador', 'Se abriría la carpeta que contiene el PDF.', 'info'],
    'add-tag': ['Etiqueta', 'En la aplicación final se abriría un selector de etiquetas.', 'info'],
    'locate': ['Localizar archivo', 'Se abriría un selector para volver a vincular el PDF.', 'info'],
    'open-external': ['Abrir con otra aplicación', 'Se lanzaría el visor predeterminado de Windows.', 'info'],
    'retry': ['Reintentando lectura', 'El documento vuelve a la cola de extracción.', 'info'],
    'confirm-import': ['Importación simulada', 'El prototipo no lee archivos reales. En la app se añadirían referencias.', 'success'],
    'bulk': ['Selección actualizada', 'Acción simulada sobre los documentos seleccionados.', 'success']
  };

  function showToast(title, msg, tone = 'info', actionLabel = null, actionFn = null) {
    const root = $('#toast-root');
    const el = document.createElement('div');
    el.className = 'toast';
    el.setAttribute('role', 'status');
    const ic = tone === 'success' ? 'check' : tone === 'danger' ? 'alertCircle' : tone === 'warning' ? 'alertTriangle' : 'info';
    el.innerHTML = `<span class="toast__icon ${tone}">${icon(ic)}</span>
      <div class="toast__body">
        <div class="toast__title">${esc(title)}</div>
        <div class="toast__msg">${esc(msg)}</div>
        ${actionLabel ? `<button class="toast__action" data-act="toast-action">${esc(actionLabel)}</button>` : ''}
      </div>
      <button class="toast__close" data-act="close-toast" aria-label="Cerrar aviso">${icon('x', 'icon--sm')}</button>`;
    root.appendChild(el);
    if (actionFn) {
      el.querySelector('[data-act="toast-action"]').addEventListener('click', () => { actionFn(); });
    }
    const timer = setTimeout(() => el.remove(), 5200);
    el.querySelector('[data-act="close-toast"]').addEventListener('click', () => { clearTimeout(timer); el.remove(); });
  }

  function toastKey(key) {
    const def = TOAST_TYPES[key];
    if (!def) { showToast('Acción simulada', 'Este control es una demostración del prototipo.', 'info'); return; }
    showToast(def[0], def[1], def[2]);
  }

  /* ------------------------------------------------------------------ */
  /* 17. Acciones                                                       */
  /* ------------------------------------------------------------------ */
  function setFilter(filter, tag = null) {
    state.filter = filter;
    state.tag = tag;
    state.selection = [];
    state.detailsOpen = false;
    state.detailsId = null;
    state.sidebarOpen = false;
    if (state.route !== 'biblioteca') go('biblioteca');
    else { renderAll(); const v = $('#view'); if (v) v.scrollTop = 0; }
  }

  function showAll() { setFilter('todas'); }

  function toggleSelection(id) {
    const i = state.selection.indexOf(id);
    if (i >= 0) state.selection.splice(i, 1);
    else state.selection.push(id);
    state.detailsOpen = state.selection.length > 0;
    state.detailsId = state.selection[state.selection.length - 1] || null;
  }

  function openDetails(id, additive = false) {
    if (!docById(id)) return;
    if (additive) toggleSelection(id);
    else { state.selection = [id]; state.detailsId = id; state.detailsOpen = true; }
    state.menu = null;
    renderAll();
  }

  function closeDetails() {
    state.detailsOpen = false;
    state.detailsId = null;
    state.selection = [];
    renderAll();
  }

  function openReader(id, page) {
    const doc = docById(id);
    if (!doc) return;
    if (state.route !== 'lector') {
      state.returnRoute = state.route;
      const v = $('#view');
      state.returnScroll = v ? v.scrollTop : 0;
    }
    state.readerId = doc.id;
    state.readerPage = clamp(Number(page) || readingPage(doc), 1, doc.pages);
    state.findOpen = false;
    state.findQuery = '';
    state.findHits = [];
    state.findIndex = 0;
    state.readerOutline = false;
    state.themePop = false;
    state.immersive = false;
    state.menu = null;
    state.detailsOpen = false;
    go('lector');
  }

  function closeReader() {
    state.readerOutline = false;
    state.findOpen = false;
    state.themePop = false;
    state.immersive = false;
    const back = state.returnRoute && state.returnRoute !== 'lector' ? state.returnRoute : 'biblioteca';
    state.restoreScroll = state.returnScroll || 0;
    go(back);
  }

  function setPage(n) {
    const doc = readerDoc();
    const page = clamp(Number(n) || 1, 1, doc.pages);
    if (page === state.readerPage) return;
    state.readerPage = page;
    renderView();
  }

  function setZoom(delta) {
    state.readerZoom = clamp(Math.round((state.readerZoom + delta) * 10) / 10, 0.6, 2);
    renderView();
  }

  function recomputeFind(doc) {
    const q = norm(state.findQuery);
    state.findHits = [];
    state.findIndex = 0;
    if (!q) return;
    const k = READER_KIND[doc.kind] || READER_KIND.informe;
    const text = norm(`${k.p2} ${k.p3} ${k.pull} ${k.p4} ${doc.excerpt}`);
    let idx = 0;
    while (idx <= text.length) {
      const found = text.indexOf(q, idx);
      if (found === -1) break;
      state.findHits.push(found);
      idx = found + q.length;
    }
  }

  function openFind() {
    const doc = readerDoc();
    state.findOpen = true;
    renderView();
    const input = $('#find-input');
    if (input) { input.focus(); input.select(); }
    recomputeFind(doc);
  }

  function updateFind() {
    const doc = readerDoc();
    recomputeFind(doc);
    renderView();
    const input = $('#find-input');
    if (input) {
      input.value = state.findQuery;
      input.focus();
      const n = input.value.length;
      try { input.setSelectionRange(n, n); } catch { /* noop */ }
    }
  }

  function cycleFind(dir) {
    if (!state.findHits.length) return;
    state.findIndex = (state.findIndex + dir + state.findHits.length) % state.findHits.length;
    renderView();
    const input = $('#find-input');
    if (input) { input.focus(); const n = input.value.length; try { input.setSelectionRange(n, n); } catch { /* noop */ } }
  }

  function toggleFav(id) {
    const doc = docById(id);
    if (!doc) return;
    doc.favorite = !doc.favorite;
    state.menu = null;
    showToast(doc.favorite ? 'Añadido a favoritos' : 'Quitado de favoritos', doc.title, 'success');
    renderAll();
  }

  function removeTag(id, tag) {
    const doc = docById(id);
    if (!doc) return;
    doc.tags = doc.tags.filter(t => t !== tag);
    if (!doc.tags.length) doc.tags = [];
    showToast('Etiqueta quitada', `«${tag}» ya no está en ${doc.title}.`, 'info');
    renderAll();
  }

  function openMenu(anchor, id) {
    const rect = anchor.getBoundingClientRect();
    state.menu = { id, x: Math.min(rect.left, window.innerWidth - 232), y: rect.bottom + 4 };
    renderOverlays();
    const first = $('.menu .menu__item');
    if (first) first.focus();
  }

  function runPalette(index) {
    const cmd = paletteItems()[index];
    if (!cmd) return;
    state.paletteOpen = false;
    renderAll();
    if (cmd.act === 'go') go(cmd.data.route);
    else if (cmd.act === 'filter') setFilter(cmd.data.filter);
    else if (cmd.act === 'open-reader') openReader(cmd.data.id);
    else handleAction(cmd.act, { dataset: cmd.data || {} }, {});
  }

  function startObScan() {
    state.onboardingStep = 1;
    state.onboardingProgress = 0;
    renderAll();
    if (state.onboardingTimer) clearInterval(state.onboardingTimer);
    state.onboardingTimer = setInterval(() => {
      if (state.route !== 'onboarding' || state.onboardingStep !== 1) {
        clearInterval(state.onboardingTimer);
        state.onboardingTimer = null;
        return;
      }
      state.onboardingProgress = Math.min(100, state.onboardingProgress + (state.onboardingProgress < 68 ? 9 : 5));
      renderView();
      if (state.onboardingProgress >= 100) {
        clearInterval(state.onboardingTimer);
        state.onboardingTimer = null;
      }
    }, 240);
  }

  function stopObScan() {
    if (state.onboardingTimer) clearInterval(state.onboardingTimer);
    state.onboardingTimer = null;
  }

  function handleAction(act, el, ev) {
    const ds = el.dataset || {};
    switch (act) {
      case 'go':
        state.sidebarOpen = false;
        go(ds.route);
        break;
      case 'filter':
        setFilter(ds.filter, ds.filter === 'tag' ? ds.tag : null);
        break;
      case 'show-all':
        showAll();
        break;
      case 'set-view':
        state.view = ds.view;
        renderAll();
        break;
      case 'set-scope':
        state.searchScope = ds.scope;
        state.searchActive = 0;
        renderAll();
        break;
      case 'suggest':
        state.query = ds.q;
        state.searchScope = 'todo';
        state.searchActive = 0;
        if (state.route !== 'buscar') go('buscar');
        else renderAll();
        break;
      case 'select-result':
        state.searchActive = Number(ds.index) || 0;
        renderView();
        break;
      case 'open-details':
        openDetails(ds.id, !!(ev && (ev.ctrlKey || ev.metaKey || ev.shiftKey)));
        break;
      case 'close-details':
        if (el.matches('.details-scrim') && ev && ev.target.closest('.details')) break;
        closeDetails();
        break;
      case 'open-reader':
        openReader(ds.id, ds.page);
        break;
      case 'close-reader':
        closeReader();
        break;
      case 'prev-page':
        setPage(state.readerPage - 1);
        break;
      case 'next-page':
        setPage(state.readerPage + 1);
        break;
      case 'go-page':
        setPage(ds.page);
        break;
      case 'zoom-in':
        setZoom(0.1);
        break;
      case 'zoom-out':
        setZoom(-0.1);
        break;
      case 'toggle-outline':
        state.readerOutline = !state.readerOutline;
        state.themePop = false;
        renderView();
        break;
      case 'open-find':
        openFind();
        break;
      case 'close-find':
        state.findOpen = false;
        state.findQuery = '';
        state.findHits = [];
        renderView();
        break;
      case 'find-next':
        cycleFind(1);
        break;
      case 'find-prev':
        cycleFind(-1);
        break;
      case 'toggle-theme-pop':
        state.themePop = !state.themePop;
        renderView();
        break;
      case 'set-reader-theme':
        state.readerTheme = ds.theme || 'claro';
        state.themePop = false;
        store.set('readerTheme', state.readerTheme);
        renderAll();
        break;
      case 'toggle-immersive':
        state.immersive = !state.immersive;
        renderView();
        break;
      case 'menu-doc':
        openMenu(el, ds.id);
        break;
      case 'toggle-fav':
        toggleFav(ds.id);
        break;
      case 'remove-tag':
        removeTag(ds.id, ds.tag);
        break;
      case 'add-tag':
        toastKey('add-tag');
        break;
      case 'copy-path': {
        const doc = docById(ds.id);
        if (doc && navigator.clipboard) navigator.clipboard.writeText(doc.path).catch(() => {});
        toastKey('copy-path');
        break;
      }
      case 'open-folder':
        toastKey('open-folder');
        break;
      case 'open-external':
        toastKey('open-external');
        break;
      case 'locate-doc':
        toastKey('locate');
        break;
      case 'retry-doc':
        toastKey('retry');
        break;
      case 'forget-doc':
        state.menu = null;
        closeDetails();
        showToast('Documento quitado (simulado)', 'El PDF sigue en el disco; solo se retiraría del catálogo.', 'success');
        break;
      case 'bulk-tag':
        toastKey('bulk');
        break;
      case 'bulk-fav':
        toastKey('bulk');
        break;
      case 'bulk-forget':
        closeDetails();
        toastKey('bulk');
        break;
      case 'open-first':
        openReader(ds.id);
        break;
      case 'clear-selection':
        closeDetails();
        break;
      case 'toggle-dupes':
      case 'toggle-dupes-setting':
        state.showDuplicates = !state.showDuplicates;
        renderAll();
        break;
      case 'toggle-tags':
        state.tagsExpanded = !state.tagsExpanded;
        renderChrome();
        break;
      case 'open-nav':
        state.sidebarOpen = true;
        renderChrome();
        break;
      case 'close-nav':
        state.sidebarOpen = false;
        renderChrome();
        break;
      case 'toggle-theme':
        state.themeMode = resolvedTheme() === 'dark' ? 'light' : 'dark';
        renderAll();
        break;
      case 'set-theme':
        state.themeMode = ds.value;
        renderAll();
        break;
      case 'set-density':
        state.density = ds.value;
        renderAll();
        break;
      case 'toggle-reduce-motion':
        state.reduceMotion = !state.reduceMotion;
        renderAll();
        break;
      case 'toggle-flag':
        setFlag(ds.flag, !flag(ds.flag));
        renderAll();
        break;
      case 'set-settings':
        state.settingsSection = ds.section;
        renderAll();
        break;
      case 'toast':
        toastKey(ds.toast);
        break;
      case 'shortcuts':
        state.dialog = 'shortcuts';
        renderAll();
        break;
      case 'import':
        state.dialog = 'import';
        renderAll();
        break;
      case 'confirm-import':
        state.dialog = null;
        renderAll();
        toastKey('confirm-import');
        break;
      case 'close-dialog':
        if (el.matches('.modal-backdrop') && ev && ev.target.closest('.modal')) break;
        state.dialog = null;
        renderAll();
        break;
      case 'open-palette':
        state.paletteOpen = true;
        state.paletteQuery = '';
        state.paletteActive = 0;
        renderAll();
        break;
      case 'close-palette':
        if (el.matches('.palette-backdrop') && ev && ev.target.closest('.palette')) break;
        state.paletteOpen = false;
        renderAll();
        break;
      case 'palette-run':
        runPalette(Number(ds.index) || 0);
        break;
      case 'focus-search': {
        state.paletteOpen = false;
        state.route = 'buscar';
        history.replaceState(null, '', '#buscar');
        renderAll();
        const input = $('#q');
        if (input) { input.focus(); input.select(); }
        break;
      }
      case 'clear-search':
        state.query = '';
        state.searchActive = 0;
        renderAll();
        break;
      case 'reconcile': {
        state.menu = null;
        showToast('Reconciliando biblioteca', 'Comprobando que los archivos sigan en su ubicación…', 'info');
        setTimeout(() => showToast('Biblioteca reconciliada', '20 documentos revisados · 1 archivo sigue sin localizarse.', 'success'), 1200);
        break;
      }
      case 'ob-folder': {
        const id = ds.folder;
        if (state.onboardingFolders.has(id)) state.onboardingFolders.delete(id);
        else state.onboardingFolders.add(id);
        renderView();
        break;
      }
      case 'ob-add-folder':
        showToast('Añadir carpeta', 'En la aplicación final se abriría el selector de carpetas de Windows.', 'info');
        break;
      case 'ob-scan':
        startObScan();
        break;
      case 'ob-finish':
        state.onboardingStep = 2;
        renderAll();
        break;
      case 'ob-skip':
        stopObScan();
        go('biblioteca');
        break;
      case 'ob-enter':
        go('biblioteca');
        break;
      case 'ob-restart':
        stopObScan();
        state.onboardingStep = 0;
        state.onboardingProgress = 0;
        renderAll();
        break;
      default:
        break;
    }
  }

  /* ------------------------------------------------------------------ */
  /* 18. Eventos                                                        */
  /* ------------------------------------------------------------------ */
  function isTyping(el) {
    if (!el) return false;
    return el.tagName === 'INPUT' || el.tagName === 'TEXTAREA'
      || el.tagName === 'SELECT' || el.isContentEditable;
  }

  function openPalette() {
    state.paletteOpen = true;
    state.paletteQuery = '';
    state.paletteActive = 0;
    state.menu = null;
    renderAll();
  }

  function onRoute() {
    const route = parseRoute();
    const restore = state.restoreScroll;
    if (route === 'lector' && !state.readerId) state.readerId = 'd01';
    if (route !== 'lector') {
      state.readerOutline = false;
      state.findOpen = false;
      state.themePop = false;
      state.immersive = false;
    }
    state.route = route;
    state.sidebarOpen = false;
    renderAll();
    const view = $('#view');
    if (view && route !== 'lector' && route !== 'onboarding' && restore === null) view.scrollTop = 0;
  }

  function attachEvents() {
    document.addEventListener('click', (ev) => {
      const el = ev.target.closest('[data-act]');
      if (!el) return;
      const act = el.dataset.act;
      if (act !== 'menu-doc' && state.menu) { state.menu = null; renderOverlays(); }
      ev.preventDefault();
      handleAction(act, el, ev);
    });

    // Cerrar el menú contextual al pulsar fuera de él.
    document.addEventListener('click', (ev) => {
      if (!state.menu) return;
      if (ev.target.closest('.menu')) return;
      if (ev.target.closest('[data-act="menu-doc"]')) return;
      state.menu = null;
      renderOverlays();
    }, true);

    document.addEventListener('keydown', (ev) => {
      const typing = isTyping(ev.target);
      const mod = ev.ctrlKey || ev.metaKey;

      if (ev.key === 'Enter' && ev.target && ev.target.id === 'page-input') {
        ev.preventDefault();
        setPage(ev.target.value);
        ev.target.blur();
        return;
      }
      if (ev.key === 'Enter' && ev.target && ev.target.matches && ev.target.matches('[data-role="find-input"]')) {
        ev.preventDefault();
        cycleFind(ev.shiftKey ? -1 : 1);
        return;
      }

      if (state.paletteOpen) {
        const items = paletteItems();
        if (ev.key === 'Escape') { ev.preventDefault(); state.paletteOpen = false; renderAll(); }
        else if (ev.key === 'ArrowDown') { ev.preventDefault(); state.paletteActive = items.length ? (state.paletteActive + 1) % items.length : 0; renderOverlays(); }
        else if (ev.key === 'ArrowUp') { ev.preventDefault(); state.paletteActive = items.length ? (state.paletteActive - 1 + items.length) % items.length : 0; renderOverlays(); }
        else if (ev.key === 'Enter') { ev.preventDefault(); runPalette(state.paletteActive); }
        return;
      }

      if (state.dialog) {
        if (ev.key === 'Escape') { state.dialog = null; renderAll(); }
        return;
      }

      if (ev.key === 'Escape') {
        if (state.menu) { state.menu = null; renderOverlays(); return; }
        if (state.findOpen) { state.findOpen = false; state.findQuery = ''; state.findHits = []; renderView(); return; }
        if (state.themePop) { state.themePop = false; renderView(); return; }
        if (state.detailsOpen) { closeDetails(); return; }
        if (state.route === 'lector') { closeReader(); return; }
        return;
      }

      if (mod && (ev.key === 'k' || ev.key === 'K')) { ev.preventDefault(); openPalette(); return; }
      if (mod && (ev.key === 'o' || ev.key === 'O')) { ev.preventDefault(); state.dialog = 'import'; renderAll(); return; }
      if (mod && ev.key === ',') { ev.preventDefault(); go('ajustes'); return; }
      if (ev.key === 'F1') { ev.preventDefault(); state.dialog = 'shortcuts'; renderAll(); return; }
      if (ev.key === 'F5') { ev.preventDefault(); handleAction('reconcile', { dataset: {} }, ev); return; }
      if (mod && (ev.key === '1' || ev.key === '2')) {
        ev.preventDefault();
        state.view = ev.key === '1' ? 'grid' : 'list';
        renderAll();
        return;
      }
      if (mod && (ev.key === 'f' || ev.key === 'F')) {
        ev.preventDefault();
        if (state.route === 'lector') openFind();
        else handleAction('focus-search', { dataset: {} }, ev);
        return;
      }

      if (state.route === 'lector' && !typing) {
        if (mod && (ev.key === '+' || ev.key === '=')) { ev.preventDefault(); setZoom(0.1); return; }
        if (mod && ev.key === '-') { ev.preventDefault(); setZoom(-0.1); return; }
        if (mod && ev.key === '0') { ev.preventDefault(); state.readerZoom = 1; renderView(); return; }
        if (ev.key === 'ArrowRight') { ev.preventDefault(); setPage(state.readerPage + 1); return; }
        if (ev.key === 'ArrowLeft') { ev.preventDefault(); setPage(state.readerPage - 1); return; }
        if (ev.key === 'i' || ev.key === 'I') { ev.preventDefault(); state.readerOutline = !state.readerOutline; renderView(); return; }
      }

      if (!typing && ev.key === '/') { ev.preventDefault(); handleAction('focus-search', { dataset: {} }, ev); }
    });

    // Abrir / ver detalles desde el foco de una tarjeta o fila.
    document.addEventListener('keydown', (ev) => {
      if (ev.key !== 'Enter' && ev.key !== ' ') return;
      const hit = ev.target && ev.target.closest ? ev.target.closest('.card-hit, .row-hit') : null;
      if (!hit) return;
      ev.preventDefault();
      if (ev.key === 'Enter') openReader(hit.dataset.id);
      else openDetails(hit.dataset.id, ev.ctrlKey || ev.metaKey || ev.shiftKey);
    });

    document.addEventListener('input', (ev) => {
      const t = ev.target;
      if (t.id === 'palette-input') {
        state.paletteQuery = t.value;
        state.paletteActive = 0;
        renderOverlays();
        return;
      }
      if (t.matches('[data-role="search-input"]')) {
        state.query = t.value;
        state.searchActive = 0;
        if (state.route !== 'buscar') {
          state.route = 'buscar';
          history.replaceState(null, '', '#buscar');
        }
        renderView();
        return;
      }
      if (t.matches('[data-role="find-input"]')) {
        state.findQuery = t.value;
        updateFind();
      }
    });

    document.addEventListener('change', (ev) => {
      const t = ev.target;
      if (t.dataset.role === 'sort') { state.sort = t.value; renderAll(); }
      else if (t.dataset.role === 'reader-theme-setting') {
        state.readerTheme = t.value;
        store.set('readerTheme', state.readerTheme);
        renderAll();
      } else if (t.dataset.role === 'zoom-setting') {
        showToast('Zoom inicial', `Los documentos se abrirán al ${t.value}.`, 'info');
      }
    });

    window.addEventListener('hashchange', onRoute);

    const mq = window.matchMedia('(prefers-color-scheme: light)');
    if (mq.addEventListener) mq.addEventListener('change', () => { if (state.themeMode === 'system') renderAll(); });
  }

  /* ------------------------------------------------------------------ */
  /* 19. Arranque                                                       */
  /* ------------------------------------------------------------------ */
  function boot() {
    const route = parseRoute();
    state.route = route;
    if (!location.hash) history.replaceState(null, '', '#biblioteca');
    if (route === 'lector' && !state.readerId) state.readerId = 'd01';
    attachEvents();
    applyTheme();
    renderAll();
  }

  boot();
})();
