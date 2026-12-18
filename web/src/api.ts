import type { AppConfig, HardwareNode, Layout, SdFileEntry, StatusResponse } from './types';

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

async function apiFetch<T>(url: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  const pin = getSavedPin();
  if (pin) headers.set('X-Pin', pin);
  if (init?.body && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }

  const res = await fetch(url, { ...init, headers });
  if (res.status === 401) {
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
  status: () => apiFetch<StatusResponse>('/api/status'),
  getConfig: () => apiFetch<AppConfig>('/api/config'),
  putConfig: (cfg: AppConfig) =>
    apiFetch<AppConfig>('/api/config', { method: 'PUT', body: JSON.stringify(cfg) }),
  getLayout: () => apiFetch<Layout>('/api/layout'),
  putLayout: (layout: Layout) =>
    apiFetch<Layout>('/api/layout', { method: 'PUT', body: JSON.stringify(layout) }),
  resetLayout: () => apiFetch<Layout>('/api/layout/reset', { method: 'POST' }),
  switchScreen: (id: number) =>
    apiFetch<void>('/api/screen', { method: 'POST', body: JSON.stringify({ id }) }),
  sensors: () => apiFetch<HardwareNode[]>('/api/sensors'),
  sdLogs: () => apiFetch<SdFileEntry[]>('/api/sd/logs'),
  sdReadText: async (name: string, signal?: AbortSignal): Promise<string> => {
    const headers = new Headers();
    const pin = getSavedPin();
    if (pin) headers.set('X-Pin', pin);
    const res = await fetch(`/api/sd/logs/${encodeURIComponent(name)}`, { headers, signal });
    if (res.status === 401) throw new UnauthorizedError();
    if (!res.ok) {
      const txt = await res.text();
      throw new Error(txt || `HTTP ${res.status}`);
    }
    return res.text();
  },
  sdWipe: () => apiFetch<{ ok: boolean }>('/api/sd/wipe', { method: 'POST' }),
  sdDownloadUrl: (name: string) => {
    const pin = getSavedPin();
    const q = pin ? `?pin=${encodeURIComponent(pin)}` : '';
    return `/api/sd/logs/${encodeURIComponent(name)}${q}`;
  },
};

export function createWsClient(
  onMessage: (raw: unknown) => void,
  onOpenState: (open: boolean) => void
) {
  let ws: WebSocket | null = null;
  let closed = false;
  let retryTimer: number | null = null;

  const connect = () => {
    if (closed) return;
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const pin = getSavedPin();
    const q = pin ? `?pin=${encodeURIComponent(pin)}` : '';
    ws = new WebSocket(`${proto}//${location.host}/ws${q}`);
    ws.onopen = () => onOpenState(true);
    ws.onclose = () => {
      onOpenState(false);
      if (!closed) {
        retryTimer = window.setTimeout(connect, 1500);
      }
    };
    ws.onmessage = (ev) => {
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
    reconnect() {
      ws?.close();
    },
    close() {
      closed = true;
      if (retryTimer !== null) clearTimeout(retryTimer);
      ws?.close();
    },
  };
}
