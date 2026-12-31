import { useCallback, useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { api, createWsClient, ensureWidgetFontsLoaded, onUnauthorized, setSavedPin, UnauthorizedError } from './api';
import { EditorTab } from './tabs/EditorTab';
import { LogViewerTab } from './tabs/LogViewerTab';
import { MirrorTab } from './tabs/MirrorTab';
import { SensorsTab } from './tabs/SensorsTab';
import { SettingsTab } from './tabs/SettingsTab';
import type { AppConfig, DeviceStatus, FontFamilyItem, Layout, PortInfo, Screen3Data, UiSettings, UiTheme, WsEvent } from './types';
import { applyUiToDom, DEFAULT_UI, normalizeUiSettings, saveUiLocal, setWebUiBgImage, UI_THEMES } from './utils/appearance';

type Tab = 'mirror' | 'sensors' | 'editor' | 'logs' | 'settings';

const TAB_ITEMS: [Tab, string][] = [
  ['mirror', 'Mirror'],
  ['sensors', 'Sensors'],
  ['editor', 'Editor'],
  ['logs', 'Logs'],
  ['settings', 'Settings'],
];

const EMPTY_S3: Screen3Data = { nic: 'NIC', down: 0, up: 0, down_pk: 0, up_pk: 0, unit: 'Mbps' };

export function App() {
  const [tab, setTab] = useState<Tab>('mirror');
  const [wsOpen, setWsOpen] = useState(false);
  const [needPin, setNeedPin] = useState(false);
  const [pinInput, setPinInput] = useState('');
  const [pinError, setPinError] = useState<string | null>(null);

  const [config, setConfig] = useState<AppConfig | null>(null);
  const [ui, setUi] = useState<UiSettings>(DEFAULT_UI);
  const [previewLayout, setPreviewLayout] = useState<Layout | null>(null);
  const [layoutRev, setLayoutRev] = useState(0);
  const [device, setDevice] = useState<DeviceStatus>({
    connected: false,
    port: null,
    fw: null,
    board: null,
    active_screen: 0,
    sd_ok: false,
    sd_mb: 0,
    layout_ver: 1,
  });
  const [ports, setPorts] = useState<PortInfo[]>([]);
  const [nics, setNics] = useState<string[]>([]);
  const [liveValues, setLiveValues] = useState<Record<string, number>>({});
  const [s1Data, setS1Data] = useState<Record<string, string | number>>({});
  const [s2Rows, setS2Rows] = useState<[string, string][]>([]);
  const [s3Data, setS3Data] = useState<Screen3Data>(EMPTY_S3);
  const [downHist, setDownHist] = useState<number[]>([]);
  const [upHist, setUpHist] = useState<number[]>([]);
  const [customBgUrl, setCustomBgUrl] = useState<string | null>(null);
  const [bgPreviewRev, setBgPreviewRev] = useState(0);
  const [fonts, setFonts] = useState<FontFamilyItem[]>([]);
  const sparkHistRef = useRef<Record<string, number[]>>(Object.create(null));
  const wsRef = useRef<ReturnType<typeof createWsClient> | null>(null);
  const activeLayoutRef = useRef<Layout | null>(null);
  const pinDialogRef = useRef<HTMLDialogElement>(null);

  const effectiveLayout = previewLayout ?? config?.layout ?? null;
  activeLayoutRef.current = effectiveLayout;
  const editorS1Data = useMemo(() => ({ ...liveValues, ...s1Data }), [liveValues, s1Data]);
  const activeBg = effectiveLayout?.bg ?? '';

  useEffect(() => {
    const label = TAB_ITEMS.find(([key]) => key === tab)?.[1] ?? 'Mirror';
    document.title = `${label} | ESP32 Hardware Monitor`;
  }, [tab]);

  useEffect(() => {
    const dlg = pinDialogRef.current;
    if (!dlg) return;
    if (needPin && !dlg.open) {
      dlg.showModal();
    } else if (!needPin && dlg.open) {
      dlg.close();
    }
  }, [needPin]);

  useEffect(() => {
    let active = true;
    let createdUrl: string | null = null;
    if (ui.bg_rev <= 0 || needPin) {
      setWebUiBgImage(null);
      return;
    }
    api
      .fetchWebUiBackgroundUrl(ui.bg_rev)
      .then((url) => {
        if (!active) {
          if (url) URL.revokeObjectURL(url);
          return;
        }
        createdUrl = url;
        setWebUiBgImage(url);
      })
      .catch(() => {
        if (active) setWebUiBgImage(null);
      });
    return () => {
      active = false;
      setWebUiBgImage(null);
      if (createdUrl) URL.revokeObjectURL(createdUrl);
    };
  }, [ui.bg_rev, needPin]);

  useEffect(() => {
    let active = true;
    let createdUrl: string | null = null;
    if (!activeBg.startsWith('sd:') || needPin) {
      setCustomBgUrl((prev) => {
        if (prev) URL.revokeObjectURL(prev);
        return null;
      });
      return;
    }
    const name = activeBg.slice(3);
    api
      .fetchBackgroundPreviewUrl(name)
      .then((url) => {
        if (!active) {
          if (url) URL.revokeObjectURL(url);
          return;
        }
        createdUrl = url;
        setCustomBgUrl((prev) => {
          if (prev) URL.revokeObjectURL(prev);
          return url;
        });
      })
      .catch(() => {
        if (active) {
          setCustomBgUrl((prev) => {
            if (prev) URL.revokeObjectURL(prev);
            return null;
          });
        }
      });
    return () => {
      active = false;
      if (createdUrl) {
        URL.revokeObjectURL(createdUrl);
      }
    };
  }, [activeBg, needPin, bgPreviewRev]);

  const loadBootstrap = useCallback(async () => {
    try {
      const cfg = await api.getConfig();
      const [st, fontList] = await Promise.all([
        api.status(),
        api.listFonts().catch(() => [] as FontFamilyItem[]),
      ]);
      const normalizedUi = normalizeUiSettings(cfg.ui);
      applyUiToDom(normalizedUi);
      saveUiLocal(normalizedUi);
      setUi(normalizedUi);
      setConfig({ ...cfg, ui: normalizedUi });
      setPreviewLayout(null);
      setFonts(fontList);
      ensureWidgetFontsLoaded(cfg.layout.widgets, fontList);
      setLayoutRev((r) => r + 1);
      setDevice(st.device);
      setPorts(st.ports);
      setNics(st.nics);
      setNeedPin(false);
      setPinError(null);
    } catch (err) {
      if (err instanceof UnauthorizedError) {
        setConfig(null);
        setNeedPin(true);
      }
    }
  }, []);

  const authed = !needPin && config !== null;

  useEffect(() => {
    return onUnauthorized(() => {
      setNeedPin(true);
      setConfig(null);
      setPreviewLayout(null);
      setWsOpen(false);
    });
  }, []);

  useEffect(() => {
    if (needPin) return;
    loadBootstrap();
  }, [loadBootstrap, needPin]);

  useEffect(() => {
    if (!authed) return;
    const timer = window.setInterval(async () => {
      try {
        const st = await api.status();
        setDevice(st.device);
        setPorts(st.ports);
        setNics(st.nics);
      } catch (err) {
        if (err instanceof UnauthorizedError) setNeedPin(true);
      }
    }, 3000);
    return () => window.clearInterval(timer);
  }, [authed]);

  useEffect(() => {
    if (!authed) {
      wsRef.current?.close();
      wsRef.current = null;
      return;
    }
    const client = createWsClient((raw) => {
      if (!raw || typeof raw !== 'object') return;
      const ev = raw as Partial<WsEvent>;
      if (ev.t === 'status' && typeof ev.connected === 'boolean') {
        setDevice(ev as DeviceStatus);
      } else if (ev.t === 'screen' && typeof ev.id === 'number') {
        setDevice((prev) => ({ ...prev, active_screen: ev.id as number }));
      } else if (
        ev.t === 'telemetry' &&
        ev.values &&
        typeof ev.values === 'object' &&
        ev.s1 &&
        typeof ev.s1 === 'object' &&
        Array.isArray(ev.s2) &&
        ev.s3 &&
        typeof ev.s3 === 'object'
      ) {
        setLiveValues(ev.values);
        setS1Data(ev.s1);
        setS2Rows(ev.s2);
        setS3Data(ev.s3);
        if (typeof ev.scr === 'number') {
          setDevice((prev) => ({ ...prev, active_screen: ev.scr as number }));
        }
        setDownHist((prev) => [...prev.slice(-59), ev.s3!.down]);
        setUpHist((prev) => [...prev.slice(-59), ev.s3!.up]);

        for (const [k, v] of Object.entries(ev.s1)) {
          if (typeof v === 'number' && Number.isFinite(v)) {
            const arr = Object.hasOwn(sparkHistRef.current, k) ? sparkHistRef.current[k] : [];
            sparkHistRef.current[k] = [...arr.slice(-29), v];
          }
        }
        const activeLayout = activeLayoutRef.current;
        if (activeLayout) {
          for (const w of activeLayout.widgets) {
            if (w.type === 'sparkline' && w.sensor && !Object.hasOwn(ev.s1, w.sensor)) {
              const v = Object.hasOwn(ev.values, w.sensor) ? ev.values[w.sensor] : undefined;
              if (typeof v === 'number' && Number.isFinite(v)) {
                const arr = Object.hasOwn(sparkHistRef.current, w.sensor)
                  ? sparkHistRef.current[w.sensor]
                  : [];
                sparkHistRef.current[w.sensor] = [...arr.slice(-29), v];
              }
            }
          }
        }
      }
    }, setWsOpen);
    wsRef.current = client;
    return () => {
      client.close();
      if (wsRef.current === client) wsRef.current = null;
    };
  }, [authed]);

  const handleSwitchScreen = async (id: number) => {
    setDevice((prev) => ({ ...prev, active_screen: id }));
    if (wsOpen && wsRef.current) {
      wsRef.current.send({ t: 'scr', id });
    } else {
      api.switchScreen(id).catch(() => {});
    }
  };

  const handleSubscribeAll = useCallback((en: boolean) => {
    wsRef.current?.send({ t: 'sub_all', en });
  }, []);

  const handleLivePreview = (layout: Layout) => {
    setPreviewLayout(layout);
    wsRef.current?.send({ t: 'layout_preview', layout });
  };

  const handleSaveLayout = async (layout: Layout) => {
    const saved = await api.putLayout(layout);
    setPreviewLayout(null);
    setConfig((prev) => (prev ? { ...prev, layout: saved } : prev));
    setLayoutRev((r) => r + 1);
  };

  const handleResetLayout = async () => {
    const def = await api.resetLayout();
    setPreviewLayout(null);
    setConfig((prev) => (prev ? { ...prev, layout: def } : prev));
    setLayoutRev((r) => r + 1);
  };

  const handleServerLayoutOrBgChange = (layout?: Layout | null) => {
    if (layout) {
      setPreviewLayout(null);
      setConfig((prev) => (prev ? { ...prev, layout } : prev));
      setLayoutRev((r) => r + 1);
    }
    setBgPreviewRev((r) => r + 1);
  };

  const handleSaveConfig = async (next: AppConfig) => {
    const saved = await api.putConfig(next);
    const normalizedUi = normalizeUiSettings(saved.ui);
    setUi(normalizedUi);
    setConfig({ ...saved, ui: normalizedUi });
  };

  const handleUpdateUi = async (
    patch: Partial<Pick<UiSettings, 'theme' | 'density' | 'bg_scrim' | 'corners' | 'card_opacity'>>
  ) => {
    const prev = ui;
    const optimistic: UiSettings = normalizeUiSettings({ ...prev, ...patch, bg_rev: prev.bg_rev });
    setUi(optimistic);
    applyUiToDom(optimistic);
    saveUiLocal(optimistic);
    try {
      const saved = normalizeUiSettings(
        await api.putUi({
          theme: optimistic.theme,
          density: optimistic.density,
          bg_scrim: optimistic.bg_scrim,
          corners: optimistic.corners,
          card_opacity: optimistic.card_opacity,
        })
      );
      setUi(saved);
      applyUiToDom(saved);
      saveUiLocal(saved);
      setConfig((cfg) => (cfg ? { ...cfg, ui: saved } : cfg));
    } catch (err) {
      setUi(prev);
      applyUiToDom(prev);
      saveUiLocal(prev);
      throw err;
    }
  };

  const handleUiReplaced = (nextUi: UiSettings) => {
    const normalized = normalizeUiSettings(nextUi);
    setUi(normalized);
    applyUiToDom(normalized);
    saveUiLocal(normalized);
    setConfig((cfg) => (cfg ? { ...cfg, ui: normalized } : cfg));
  };

  const submitPin = async (e: Event) => {
    e.preventDefault();
    setPinError(null);
    const candidate = pinInput.trim();
    if (!candidate) {
      setPinError('Enter PIN');
      return;
    }
    try {
      await api.verifyPin(candidate);
      setSavedPin(candidate);
      setPinInput('');
      setNeedPin(false);
    } catch (err) {
      if (err instanceof UnauthorizedError) {
        setPinError('Invalid PIN');
      } else {
        setPinError(err instanceof Error ? err.message : 'Connection failed');
      }
    }
  };

  return (
    <div class="shell">
      <header class="topbar">
        <div class="brand">
          <span>ESP32 Hardware Monitor</span>
        </div>

        <nav class="nav-tabs" aria-label="Primary">
          {TAB_ITEMS.map(([key, label]) => (
            <button
              key={key}
              type="button"
              class={`tab-btn ${tab === key ? 'active' : ''}`}
              aria-current={tab === key ? 'page' : undefined}
              onClick={() => {
                if (tab === 'editor' && key !== 'editor') {
                  setPreviewLayout(null);
                  wsRef.current?.send({ t: 'layout_preview_clear' });
                }
                setTab(key);
              }}
            >
              {label}
            </button>
          ))}
        </nav>

        <div class="topbar-meta">
          <label htmlFor="topbar-theme" class="visually-hidden">
            Theme
          </label>
          <select
            id="topbar-theme"
            class="topbar-theme-select"
            aria-label="Theme"
            value={ui.theme}
            onChange={(e) => {
              const theme = (e.target as HTMLSelectElement).value as UiTheme;
              handleUpdateUi({ theme }).catch(() => {});
            }}
          >
            {UI_THEMES.map((t) => (
              <option key={t.id} value={t.id}>
                {t.label}
              </option>
            ))}
          </select>
          <span class="pill">
            <span class={`dot ${device.connected ? 'ok' : 'off'}`} aria-hidden="true" />
            {device.connected ? `ESP32 ${device.port}` : 'ESP32 Offline'}
          </span>
          <span class="pill">
            <span class={`dot ${wsOpen ? 'ok' : 'off'}`} aria-hidden="true" />
            {wsOpen ? 'Live' : 'Reconnecting'}
          </span>
        </div>
      </header>

      <main id="main-content">
        {!config ? (
          <div class="card" style={{ textAlign: 'center', padding: '32px', color: 'var(--muted)' }}>
            Loading host configuration...
          </div>
        ) : (
          <>
            {tab === 'mirror' && (
              <MirrorTab
                device={device}
                layout={previewLayout ?? config.layout}
                s1Data={previewLayout ? editorS1Data : s1Data}
                s2Rows={s2Rows}
                s3Data={s3Data}
                downHistory={downHist}
                upHistory={upHist}
                sparkHistories={sparkHistRef.current}
                customBgUrl={customBgUrl}
                onSwitchScreen={handleSwitchScreen}
              />
            )}
            {tab === 'sensors' && (
              <SensorsTab
                config={config}
                liveValues={liveValues}
                onSubscribeAll={handleSubscribeAll}
                onSaveConfig={handleSaveConfig}
              />
            )}
            {tab === 'editor' && (
              <EditorTab
                layout={config.layout}
                layoutRev={layoutRev}
                s1Data={editorS1Data}
                liveValues={liveValues}
                slotMappings={config.slot_mappings}
                s3Data={s3Data}
                sparkHistories={sparkHistRef.current}
                fonts={fonts}
                customBgUrl={customBgUrl}
                sdOk={device.sd_ok}
                connected={device.connected}
                onSubscribeAll={handleSubscribeAll}
                onBgChanged={handleServerLayoutOrBgChange}
                onLayoutReplaced={handleServerLayoutOrBgChange}
                onLivePreview={handleLivePreview}
                onSaveLayout={handleSaveLayout}
                onResetLayout={handleResetLayout}
              />
            )}
            {tab === 'logs' && <LogViewerTab />}
            {tab === 'settings' && (
              <SettingsTab
                config={config}
                ui={ui}
                ports={ports}
                nics={nics}
                onSaveConfig={handleSaveConfig}
                onUpdateUi={handleUpdateUi}
                onUiReplaced={handleUiReplaced}
                onSdWiped={handleServerLayoutOrBgChange}
              />
            )}
          </>
        )}
      </main>

      <dialog
        ref={pinDialogRef}
        class="pin-dialog"
        aria-labelledby="pin-dialog-title"
        onCancel={(e) => {
          if (needPin) e.preventDefault();
        }}
      >
        <form class="pin-dialog-form" onSubmit={submitPin}>
          <h2 id="pin-dialog-title" class="card-title">LAN PIN Required</h2>
          <div class="field">
            <label htmlFor="lan-pin-unlock">Enter PIN configured in Settings</label>
            <input
              id="lan-pin-unlock"
              type="password"
              inputMode="numeric"
              autocomplete="one-time-code"
              autofocus
              value={pinInput}
              onInput={(e) => {
                setPinError(null);
                setPinInput((e.target as HTMLInputElement).value);
              }}
            />
          </div>
          {pinError && (
            <div role="alert" style={{ color: 'var(--err)', fontSize: '12.5px', marginBottom: '10px' }}>
              {pinError}
            </div>
          )}
          <button type="submit" class="btn primary" style={{ width: '100%' }}>
            Unlock Dashboard
          </button>
        </form>
      </dialog>
    </div>
  );
}
