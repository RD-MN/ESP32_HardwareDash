import type { AppConfig, BgListResponse, FontFamilyItem, HardwareNode, Layout, SdFileEntry, StatusResponse, UiCorners, UiDensity, UiSettings, UiTheme } from './types';

const PIN_KEY = 'esp32_hwm_lan_pin';

export function getSavedPin(): string {
  return sessionStorage.getItem(PIN_KEY) ?? '';
}

export function setSavedPin(pin: string): void {
  if (pin) {
    sessionStorage.setItem(PIN_KEY, pin);
  } else {
    sessionStorage.removeItem(PIN_KEY);
  }
}

export class UnauthorizedError extends Error {
  constructor() {
    super('PIN required');
  }
}

const unauthorizedListeners = new Set<() => void>();

export function onUnauthorized(cb: () => void): () => void {
  unauthorizedListeners.add(cb);
  return () => {
    unauthorizedListeners.delete(cb);
  };
}

function notifyUnauthorized(): void {
  setSavedPin('');
  for (const cb of unauthorizedListeners) {
    cb();
  }
}

async function apiFetch<T>(url: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  const pin = getSavedPin();
  if (pin && !headers.has('X-Pin')) headers.set('X-Pin', pin);
  headers.set('X-Requested-With', 'esp32-hwm');
  if (init?.body && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }

  const res = await fetch(url, { ...init, headers });
  if (res.status === 401) {
    notifyUnauthorized();
    throw new UnauthorizedError();
  }
  if (!res.ok) {
    const txt = await res.text();
    throw new Error(txt || `HTTP ${res.status}`);
  }
  if (res.status === 204) {
    return undefined as T;
  }
  return (await res.json()) as T;
}

export const api = {
  verifyPin: async (pin: string): Promise<void> => {
    const headers = new Headers({
      'X-Requested-With': 'esp32-hwm',
      ...(pin ? { 'X-Pin': pin } : {}),
    });
    const res = await fetch('/api/status', { headers });
    if (res.status === 401) {
      throw new UnauthorizedError();
    }
    if (!res.ok) {
      const txt = await res.text();
      throw new Error(txt || `HTTP ${res.status}`);
    }
  },
  status: () => apiFetch<StatusResponse>('/api/status'),
  getConfig: () => apiFetch<AppConfig>('/api/config'),
  putConfig: (cfg: AppConfig) =>
    apiFetch<AppConfig>('/api/config', { method: 'PUT', body: JSON.stringify(cfg) }),
  getUi: () => apiFetch<UiSettings>('/api/ui'),
  putUi: (ui: { theme: UiTheme; density: UiDensity; bg_scrim: number; corners: UiCorners; card_opacity: number }) =>
    apiFetch<UiSettings>('/api/ui', { method: 'PUT', body: JSON.stringify(ui) }),
  uploadWebUiBackground: (data_b64: string) =>
    apiFetch<UiSettings>('/api/ui/background', {
      method: 'POST',
      body: JSON.stringify({ data_b64 }),
    }),
  deleteWebUiBackground: () =>
    apiFetch<UiSettings>('/api/ui/background', { method: 'DELETE' }),
  fetchWebUiBackgroundUrl: async (rev: number): Promise<string | null> => {
    const headers = new Headers({ 'X-Requested-With': 'esp32-hwm' });
    const pin = getSavedPin();
    if (pin) headers.set('X-Pin', pin);
    const res = await fetch(`/api/ui/background?rev=${encodeURIComponent(String(rev))}`, {
      headers,
      cache: 'no-store',
    });
    if (res.status === 401) {
      notifyUnauthorized();
      throw new UnauthorizedError();
    }
    if (!res.ok) return null;
    const blob = await res.blob();
    return URL.createObjectURL(blob);
  },
  putLayout: (layout: Layout) =>
    apiFetch<Layout>('/api/layout', { method: 'PUT', body: JSON.stringify(layout) }),
  resetLayout: () => apiFetch<Layout>('/api/layout/reset', { method: 'POST' }),
  switchScreen: (id: number) =>
    apiFetch<void>('/api/screen', { method: 'POST', body: JSON.stringify({ id }) }),
  sensors: () => apiFetch<HardwareNode[]>('/api/sensors'),
  sdLogs: (signal?: AbortSignal) => apiFetch<SdFileEntry[]>('/api/sd/logs', { signal }),
  sdReadText: async (
    name: string,
    opts?: { tail?: number; offset?: number; signal?: AbortSignal }
  ): Promise<{ text: string; fileSize: number; startOffset: number }> => {
    const headers = new Headers({ 'X-Requested-With': 'esp32-hwm' });
    const pin = getSavedPin();
    if (pin) headers.set('X-Pin', pin);
    const params = new URLSearchParams();
    if (opts?.tail && opts.tail > 0) params.set('tail', String(opts.tail));
    if (opts?.offset && opts.offset > 0) params.set('offset', String(opts.offset));
    const qs = params.toString();
    const url = `/api/sd/logs/${encodeURIComponent(name)}${qs ? `?${qs}` : ''}`;
    const res = await fetch(url, { headers, signal: opts?.signal });
    if (res.status === 401) {
      notifyUnauthorized();
      throw new UnauthorizedError();
    }
    if (!res.ok) {
      const txt = await res.text();
      throw new Error(txt || `HTTP ${res.status}`);
    }
    const fileSize = Number(res.headers.get('X-SD-File-Size') ?? '0') || 0;
    const startOffset = Number(res.headers.get('X-SD-Start-Offset') ?? '0') || 0;
    const text = await res.text();
    return { text, fileSize, startOffset };
  },
  sdWipe: () => apiFetch<{ ok: boolean; layout?: Layout | null }>('/api/sd/wipe', { method: 'POST' }),
  listBackgrounds: () => apiFetch<BgListResponse>('/api/backgrounds'),
  uploadBackground: (payload: { name: string; fit: 'cover' | 'contain'; bg_color: string; data_b64: string }) =>
    apiFetch<{ ok: boolean; name: string }>('/api/backgrounds', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  deleteBackground: (name: string) =>
    apiFetch<{ ok: boolean; layout?: Layout | null }>(`/api/backgrounds/${encodeURIComponent(name)}`, { method: 'DELETE' }),
  fetchBackgroundPreviewUrl: async (name: string): Promise<string | null> => {
    const headers = new Headers({ 'X-Requested-With': 'esp32-hwm' });
    const pin = getSavedPin();
    if (pin) headers.set('X-Pin', pin);
    const res = await fetch(`/api/backgrounds/${encodeURIComponent(name)}/preview`, { headers });
    if (res.status === 401) {
      notifyUnauthorized();
      throw new UnauthorizedError();
    }
    if (!res.ok) return null;
    const blob = await res.blob();
    return URL.createObjectURL(blob);
  },
  sdDownloadFile: async (name: string): Promise<void> => {
    const headers = new Headers({ 'X-Requested-With': 'esp32-hwm' });
    const pin = getSavedPin();
    if (pin) headers.set('X-Pin', pin);
    const res = await fetch(`/api/sd/logs/${encodeURIComponent(name)}`, { headers });
    if (res.status === 401) {
      notifyUnauthorized();
      throw new UnauthorizedError();
    }
    if (!res.ok) {
      const txt = await res.text();
      throw new Error(txt || `HTTP ${res.status}`);
    }
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  },
  listFonts: () => apiFetch<FontFamilyItem[]>('/api/fonts'),
};

const loadedFontFaces = new Map<string, Promise<void>>();

export function customFontCssName(familyId: string): string {
  return `esp32f_${familyId}`;
}

export function ensureWidgetFontsLoaded(
  widgets: { font_family?: string; bold?: boolean; italic?: boolean }[],
  catalog: FontFamilyItem[]
): void {
  if (!catalog.length) return;
  const byId = new Map(catalog.map((f) => [f.id, f]));
  for (const w of widgets) {
    if (!w.font_family || w.font_family === 'montserrat') continue;
    const item = byId.get(w.font_family);
    if (!item) continue;
    const bold = Boolean(w.bold);
    const italic = Boolean(w.italic);
    const chosen: [string | undefined, number, string] =
      bold && italic && item.faces.bold_italic
        ? [item.faces.bold_italic, 700, 'italic']
        : bold && item.faces.bold
          ? [item.faces.bold, 700, 'normal']
          : italic && item.faces.italic
            ? [item.faces.italic, 400, 'italic']
            : item.faces.regular
              ? [item.faces.regular, 400, 'normal']
              : [
                  item.faces.bold ?? item.faces.italic ?? item.faces.bold_italic,
                  400,
                  'normal',
                ];
    const [faceKey, weight, style] = chosen;
    if (!faceKey || loadedFontFaces.has(faceKey)) continue;

    const cssName = customFontCssName(item.id);
    const p = (async () => {
      const headers = new Headers({ 'X-Requested-With': 'esp32-hwm' });
      const pin = getSavedPin();
      if (pin) headers.set('X-Pin', pin);
      const res = await fetch(`/api/fonts/file/${encodeURIComponent(faceKey)}`, { headers });
      if (res.status === 401) {
        notifyUnauthorized();
        throw new UnauthorizedError();
      }
      if (!res.ok) {
        throw new Error(`HTTP ${res.status}`);
      }
      const blob = await res.blob();
      const url = URL.createObjectURL(blob);
      let styleEl = document.getElementById('esp32-custom-fonts') as HTMLStyleElement | null;
      if (!styleEl) {
        styleEl = document.createElement('style');
        styleEl.id = 'esp32-custom-fonts';
        document.head.appendChild(styleEl);
      }
      styleEl.appendChild(
        document.createTextNode(
          `@font-face { font-family: "${cssName}"; src: url("${url}"); font-weight: ${weight}; font-style: ${style}; font-display: swap; }\n`
        )
      );
    })().catch(() => {
      loadedFontFaces.delete(faceKey);
    });
    loadedFontFaces.set(faceKey, p);
  }
}

export function createWsClient(
  onMessage: (raw: unknown) => void,
  onOpenState: (open: boolean) => void
) {
  let ws: WebSocket | null = null;
  let closed = false;
  let retryTimer: number | null = null;

  const connect = () => {
    if (closed) return;
    if (retryTimer !== null) {
      clearTimeout(retryTimer);
      retryTimer = null;
    }
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const pin = getSavedPin();
    const q = pin ? `?pin=${encodeURIComponent(pin)}` : '';
    const sock = new WebSocket(`${proto}//${location.host}/ws${q}`);
    ws = sock;
    sock.onopen = () => onOpenState(true);
    sock.onclose = () => {
      onOpenState(false);
      if (!closed && ws === sock) {
        retryTimer = window.setTimeout(connect, 1500);
      }
    };
    sock.onmessage = (ev) => {
      try {
        onMessage(JSON.parse(ev.data));
      } catch {
        // ignore malformed frame
      }
    };
  };

  connect();

  return {
    send(obj: unknown) {
      if (ws && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify(obj));
      }
    },
    close() {
      closed = true;
      if (retryTimer !== null) {
        clearTimeout(retryTimer);
        retryTimer = null;
      }
      if (ws) {
        ws.onopen = null;
        ws.onclose = null;
        ws.onmessage = null;
        ws.close();
        ws = null;
      }
    },
  };
}
