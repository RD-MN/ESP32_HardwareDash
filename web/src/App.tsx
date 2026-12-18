import { useCallback, useEffect, useRef, useState } from 'preact/hooks';
import { api, createWsClient, onUnauthorized, setSavedPin, UnauthorizedError } from './api';
import { EditorTab } from './tabs/EditorTab';
import { LogViewerTab } from './tabs/LogViewerTab';
import { MirrorTab } from './tabs/MirrorTab';
import { SensorsTab } from './tabs/SensorsTab';
import { SettingsTab } from './tabs/SettingsTab';
import type { AppConfig, DeviceStatus, Layout, PortInfo, Screen3Data, WsEvent } from './types';

type Tab = 'mirror' | 'sensors' | 'editor' | 'logs' | 'settings';

const EMPTY_S3: Screen3Data = { nic: 'NIC', down: 0, up: 0, down_pk: 0, up_pk: 0, unit: 'Mbps' };

export function App() {
  const [tab, setTab] = useState<Tab>('mirror');
  const [wsOpen, setWsOpen] = useState(false);
  const [needPin, setNeedPin] = useState(false);
  const [pinInput, setPinInput] = useState('');
  const [pinError, setPinError] = useState<string | null>(null);

  const [config, setConfig] = useState<AppConfig | null>(null);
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
  const sparkHistRef = useRef<Record<string, number[]>>({});
  const wsRef = useRef<ReturnType<typeof createWsClient> | null>(null);

  const loadBootstrap = useCallback(async () => {
    try {
      const [cfg, st] = await Promise.all([api.getConfig(), api.status()]);
      setConfig(cfg);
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

  useEffect(() => {
    return onUnauthorized(() => {
      setNeedPin(true);
      setConfig(null);
      setWsOpen(false);
    });
  }, []);

  useEffect(() => {
    if (needPin) return;
    loadBootstrap();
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
  }, [loadBootstrap, needPin]);

  useEffect(() => {
    if (needPin) {
      wsRef.current?.close();
      wsRef.current = null;
      return;
    }
    const client = createWsClient((raw) => {
      const ev = raw as WsEvent;
      if (ev.t === 'status') {
        setDevice(ev);
      } else if (ev.t === 'screen') {
        setDevice((prev) => ({ ...prev, active_screen: ev.id }));
      } else if (ev.t === 'telemetry') {
        setLiveValues(ev.values);
        setS1Data(ev.s1);
        setS2Rows(ev.s2);
        setS3Data(ev.s3);
        setDevice((prev) => ({ ...prev, active_screen: ev.scr }));
        setDownHist((prev) => [...prev.slice(-59), ev.s3.down]);
        setUpHist((prev) => [...prev.slice(-59), ev.s3.up]);

        for (const [k, v] of Object.entries(ev.s1)) {
          if (typeof v === 'number') {
            const arr = sparkHistRef.current[k] ?? [];
            sparkHistRef.current[k] = [...arr.slice(-29), v];
          }
        }
      }
    }, setWsOpen);
    wsRef.current = client;
    return () => {
      client.close();
      if (wsRef.current === client) wsRef.current = null;
    };
  }, [needPin]);

  const handleSwitchScreen = async (id: number) => {
    setDevice((prev) => ({ ...prev, active_screen: id }));
    wsRef.current?.send({ t: 'scr', id });
  };

  const handleSubscribeAll = useCallback((en: boolean) => {
    wsRef.current?.send({ t: 'sub_all', en });
  }, []);

  const handleLivePreview = (layout: Layout) => {
    setConfig((prev) => (prev ? { ...prev, layout } : prev));
    wsRef.current?.send({ t: 'layout_preview', layout });
  };

  const handleSaveLayout = async (layout: Layout) => {
    const saved = await api.putLayout(layout);
    setConfig((prev) => (prev ? { ...prev, layout: saved } : prev));
  };

  const handleResetLayout = async () => {
    const def = await api.resetLayout();
    setConfig((prev) => (prev ? { ...prev, layout: def } : prev));
  };

  const handleSaveConfig = async (next: AppConfig) => {
    const saved = await api.putConfig(next);
    setConfig(saved);
  };

  const submitPin = async (e: Event) => {
    e.preventDefault();
    setPinError(null);
    const candidate = pinInput.trim();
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
          <div class="brand-dot" />
          <span>ESP32 Hardware Monitor</span>
          <span style={{ color: 'var(--muted)', fontSize: '12px', fontWeight: 500 }}>ESP32 Web UI</span>
        </div>

        <nav class="nav-tabs">
          {([
            ['mirror', 'Display Mirror'],
            ['sensors', 'All Sensors'],
            ['editor', 'Screen 1 Editor'],
            ['logs', 'Log Viewer'],
            ['settings', 'Settings & SD Logs'],
          ] as [Tab, string][]).map(([key, label]) => (
            <button
              key={key}
              type="button"
              class={`tab-btn ${tab === key ? 'active' : ''}`}
              onClick={() => setTab(key)}
            >
              {label}
            </button>
          ))}
        </nav>

        <div class="row">
          <span class="pill">
            <span class={`dot ${device.connected ? 'ok' : 'off'}`} />
            {device.connected ? `ESP32 ${device.port}` : 'ESP32 Offline'}
          </span>
          <span class="pill">
            <span class={`dot ${wsOpen ? 'ok' : 'off'}`} />
            {wsOpen ? 'Live' : 'Reconnecting'}
          </span>
        </div>
      </header>

      {!config ? (
        <div class="glass-card" style={{ textAlign: 'center', padding: '32px', color: 'var(--muted)' }}>
          Loading host configuration...
        </div>
      ) : (
        <>
          {tab === 'mirror' && (
            <MirrorTab
              device={device}
              layout={config.layout}
              s1Data={s1Data}
              s2Rows={s2Rows}
              s3Data={s3Data}
              downHistory={downHist}
              upHistory={upHist}
              sparkHistories={sparkHistRef.current}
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
              s1Data={s1Data}
              s3Data={s3Data}
              sparkHistories={sparkHistRef.current}
              knownSensorKeys={Object.keys(liveValues)}
              onLivePreview={handleLivePreview}
              onSaveLayout={handleSaveLayout}
              onResetLayout={handleResetLayout}
            />
          )}
          {tab === 'logs' && <LogViewerTab />}
          {tab === 'settings' && (
            <SettingsTab
              config={config}
              ports={ports}
              nics={nics}
              onSaveConfig={handleSaveConfig}
            />
          )}
        </>
      )}

      {needPin && (
        <div class="modal-backdrop">
          <form class="glass-card" onSubmit={submitPin} style={{ width: '320px' }}>
            <div class="card-title">LAN PIN Required</div>
            <div class="field">
              <label>Enter PIN configured in Host Settings</label>
              <input
                type="password"
                autofocus
                value={pinInput}
                onInput={(e) => {
                  setPinError(null);
                  setPinInput((e.target as HTMLInputElement).value);
                }}
              />
            </div>
            {pinError && (
              <div style={{ color: 'var(--red)', fontSize: '12.5px', marginBottom: '10px' }}>
                {pinError}
              </div>
            )}
            <button type="submit" class="btn primary" style={{ width: '100%' }}>
              Unlock Dashboard
            </button>
          </form>
        </div>
      )}
    </div>
  );
}
