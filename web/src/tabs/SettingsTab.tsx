import { useEffect, useRef, useState } from 'preact/hooks';
import { api, UnauthorizedError } from '../api';
import type { AppConfig, PortInfo, UiCorners, UiDensity, UiSettings, UiTheme } from '../types';
import { applyUiToDom, DEFAULT_UI, UI_CORNERS, UI_THEMES } from '../utils/appearance';

interface Props {
  config: AppConfig;
  ui: UiSettings;
  ports: PortInfo[];
  nics: string[];
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
  onUpdateUi: (
    patch: Partial<Pick<UiSettings, 'theme' | 'density' | 'bg_scrim' | 'corners' | 'card_opacity'>>
  ) => Promise<void>;
  onUiReplaced: (ui: UiSettings) => void;
  onSdWiped: (layout?: AppConfig['layout'] | null) => void;
}

const MAX_WEBUI_BG_BYTES = 10 * 1024 * 1024;

export function SettingsTab({
  config,
  ui,
  ports,
  nics,
  onSaveConfig,
  onUpdateUi,
  onUiReplaced,
  onSdWiped,
}: Props) {
  const [draft, setDraft] = useState<AppConfig>(config);
  const [msg, setMsg] = useState<string | null>(null);
  const [msgIsErr, setMsgIsErr] = useState(false);

  const [uiMsg, setUiMsg] = useState<string | null>(null);
  const [uiErr, setUiErr] = useState<string | null>(null);
  const [bgFile, setBgFile] = useState<File | null>(null);
  const [bgBusy, setBgBusy] = useState(false);
  const [scrimDraft, setScrimDraft] = useState(ui.bg_scrim);
  const [opacityDraft, setOpacityDraft] = useState(ui.card_opacity);
  const bgInputRef = useRef<HTMLInputElement>(null);

  const [sdMsg, setSdMsg] = useState<string | null>(null);
  const [sdErr, setSdErr] = useState<string | null>(null);
  const [wipingSd, setWipingSd] = useState(false);

  useEffect(() => {
    setDraft(config);
  }, [config]);

  useEffect(() => {
    setScrimDraft(ui.bg_scrim);
  }, [ui.bg_scrim]);

  useEffect(() => {
    setOpacityDraft(ui.card_opacity);
  }, [ui.card_opacity]);

  const parseBoundedInt = (raw: string, min: number, max: number, onValid: (n: number) => void) => {
    if (raw.trim() === '') return;
    const n = Math.trunc(Number(raw));
    if (Number.isFinite(n)) onValid(Math.max(min, Math.min(max, n)));
  };

  const save = async () => {
    setMsg(null);
    setMsgIsErr(false);
    const pin = (draft.lan_pin ?? '').trim();
    if (pin && !/^\d{4,8}$/.test(pin)) {
      setMsg('LAN PIN must be 4-8 digits');
      setMsgIsErr(true);
      return;
    }
    if (draft.lan_enabled && !pin && !config.lan_pin_set) {
      setMsg('LAN PIN (4-8 digits) is required when Allow LAN is enabled');
      setMsgIsErr(true);
      return;
    }
    try {
      await onSaveConfig({ ...draft, lan_pin: pin ? pin : null });
      setMsg('Settings saved and synced.');
    } catch (err) {
      setMsg(err instanceof Error ? err.message : 'Save failed');
      setMsgIsErr(true);
    }
  };

  const updateAppearance = async (
    patch: Partial<Pick<UiSettings, 'theme' | 'density' | 'bg_scrim' | 'corners' | 'card_opacity'>>
  ) => {
    setUiErr(null);
    setUiMsg(null);
    try {
      await onUpdateUi(patch);
    } catch (err) {
      setUiErr(err instanceof Error ? err.message : 'Failed to update appearance');
    }
  };

  const uploadBg = async () => {
    if (!bgFile) return;
    if (bgFile.size > MAX_WEBUI_BG_BYTES) {
      setUiErr('Image exceeds the 10 MB limit.');
      return;
    }
    setBgBusy(true);
    setUiErr(null);
    setUiMsg(null);
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result ?? ''));
        reader.onerror = () => reject(new Error('Failed to read image file'));
        reader.readAsDataURL(bgFile);
      });
      const comma = dataUrl.indexOf(',');
      const b64 = comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl;
      const nextUi = await api.uploadWebUiBackground(b64);
      onUiReplaced(nextUi);
      setBgFile(null);
      if (bgInputRef.current) bgInputRef.current.value = '';
      setUiMsg('Background updated.');
    } catch (err) {
      if (!(err instanceof UnauthorizedError)) {
        setUiErr(err instanceof Error ? err.message : 'Upload failed');
      }
    } finally {
      setBgBusy(false);
    }
  };

  const clearBg = async () => {
    setBgBusy(true);
    setUiErr(null);
    setUiMsg(null);
    try {
      const nextUi = await api.deleteWebUiBackground();
      onUiReplaced(nextUi);
      setUiMsg('Background cleared.');
    } catch (err) {
      if (!(err instanceof UnauthorizedError)) {
        setUiErr(err instanceof Error ? err.message : 'Failed to clear background');
      }
    } finally {
      setBgBusy(false);
    }
  };

  const resetAppearance = async () => {
    setBgBusy(true);
    setUiErr(null);
    setUiMsg(null);
    try {
      if (ui.bg_rev > 0) {
        const cleared = await api.deleteWebUiBackground();
        onUiReplaced(cleared);
      }
      await onUpdateUi({
        theme: DEFAULT_UI.theme,
        density: DEFAULT_UI.density,
        bg_scrim: DEFAULT_UI.bg_scrim,
        corners: DEFAULT_UI.corners,
        card_opacity: DEFAULT_UI.card_opacity,
      });
      setScrimDraft(DEFAULT_UI.bg_scrim);
      setOpacityDraft(DEFAULT_UI.card_opacity);
      setUiMsg('Appearance reset to defaults.');
    } catch (err) {
      if (!(err instanceof UnauthorizedError)) {
        setUiErr(err instanceof Error ? err.message : 'Failed to reset appearance');
      }
    } finally {
      setBgBusy(false);
    }
  };

  const wipeSdCard = async () => {
    if (!window.confirm('Delete all files on the ESP32 microSD card?')) return;
    setWipingSd(true);
    setSdErr(null);
    setSdMsg(null);
    try {
      const res = await api.sdWipe();
      onSdWiped(res.layout);
      setSdMsg('SD card wiped and fresh logs initialized.');
    } catch (err) {
      if (!(err instanceof UnauthorizedError)) {
        setSdErr(err instanceof Error ? err.message : 'Failed to wipe SD card');
      }
    } finally {
      setWipingSd(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '16px' }}>
      <div class="card">
        <div class="card-title">
          <h1 class="card-heading">Settings</h1>
          <span class="field-hint">Hardware settings sync to the ESP32 when saved.</span>
        </div>

        <div class="settings-grid">
          <section class="card-inset">
            <h2 class="section-heading" style={{ marginBottom: '12px' }}>Serial &amp; Polling</h2>
            <div class="field">
              <label htmlFor="cfg-com-port">COM Port</label>
              <select
                id="cfg-com-port"
                value={draft.com_port ?? ''}
                onChange={(e) =>
                  setDraft({ ...draft, com_port: (e.target as HTMLSelectElement).value || null })
                }
              >
                <option value="">Auto-detect (CH340/CP210x + Handshake)</option>
                {draft.com_port && !ports.some((p) => p.name === draft.com_port) && (
                  <option value={draft.com_port}>{draft.com_port} (offline)</option>
                )}
                {ports.map((p) => (
                  <option key={p.name} value={p.name}>
                    {p.name} ({p.desc})
                  </option>
                ))}
              </select>
            </div>
            <div class="field-2col">
              <div class="field">
                <label htmlFor="cfg-baud">Baud Rate</label>
                <select
                  id="cfg-baud"
                  value={draft.baud_rate}
                  onChange={(e) =>
                    setDraft({ ...draft, baud_rate: Number((e.target as HTMLSelectElement).value) })
                  }
                >
                  <option value={460800}>460800 (Fast)</option>
                  <option value={115200}>115200 (Fallback)</option>
                </select>
              </div>
              <div class="field">
                <label htmlFor="cfg-poll">Poll Interval</label>
                <select
                  id="cfg-poll"
                  value={draft.poll_ms}
                  onChange={(e) =>
                    setDraft({ ...draft, poll_ms: Number((e.target as HTMLSelectElement).value) })
                  }
                >
                  <option value={250}>250 ms</option>
                  <option value={500}>500 ms</option>
                  <option value={1000}>1000 ms (Default)</option>
                  <option value={2000}>2000 ms</option>
                </select>
              </div>
            </div>
            <div class="field-2col">
              <div class="field">
                <label htmlFor="cfg-nic">Network Adapter (Screen 3)</label>
                <select
                  id="cfg-nic"
                  value={draft.nic_mode}
                  onChange={(e) =>
                    setDraft({ ...draft, nic_mode: (e.target as HTMLSelectElement).value })
                  }
                >
                  <option value="auto">Auto (Active Physical)</option>
                  {draft.nic_mode && draft.nic_mode !== 'auto' && !nics.includes(draft.nic_mode) && (
                    <option value={draft.nic_mode}>{draft.nic_mode} (offline)</option>
                  )}
                  {nics.map((n) => (
                    <option key={n} value={n}>{n}</option>
                  ))}
                </select>
              </div>
              <div class="field">
                <label htmlFor="cfg-net-unit">Network Unit</label>
                <select
                  id="cfg-net-unit"
                  value={draft.net_unit}
                  onChange={(e) =>
                    setDraft({ ...draft, net_unit: (e.target as HTMLSelectElement).value })
                  }
                >
                  <option value="Mbps">Mbps</option>
                  <option value="MB/s">MB/s</option>
                </select>
              </div>
            </div>
          </section>

          <section class="card-inset">
            <h2 class="section-heading" style={{ marginBottom: '12px' }}>Backlight &amp; System</h2>
            <div class="field-2col">
              <div class="field">
                <label htmlFor="cfg-dim-sec">Dim Timeout (sec)</label>
                <input
                  id="cfg-dim-sec"
                  type="number"
                  min={0}
                  max={65535}
                  value={draft.dim_sec}
                  onInput={(e) =>
                    parseBoundedInt((e.target as HTMLInputElement).value, 0, 65535, (n) =>
                      setDraft({ ...draft, dim_sec: n })
                    )
                  }
                />
              </div>
              <div class="field">
                <label htmlFor="cfg-off-sec">Off Timeout (sec)</label>
                <input
                  id="cfg-off-sec"
                  type="number"
                  min={0}
                  max={65535}
                  value={draft.off_sec}
                  onInput={(e) =>
                    parseBoundedInt((e.target as HTMLInputElement).value, 0, 65535, (n) =>
                      setDraft({ ...draft, off_sec: n })
                    )
                  }
                />
              </div>
              <div class="field">
                <label htmlFor="cfg-bri">Active Brightness ({draft.bri}%)</label>
                <input
                  id="cfg-bri"
                  type="range"
                  min={10}
                  max={100}
                  value={draft.bri}
                  onInput={(e) => setDraft({ ...draft, bri: Number((e.target as HTMLInputElement).value) })}
                />
              </div>
              <div class="field">
                <label htmlFor="cfg-dim-bri">Dim Brightness ({draft.dim_bri}%)</label>
                <input
                  id="cfg-dim-bri"
                  type="range"
                  min={5}
                  max={60}
                  value={draft.dim_bri}
                  onInput={(e) => setDraft({ ...draft, dim_bri: Number((e.target as HTMLInputElement).value) })}
                />
              </div>
            </div>
            <div class="field-hint" style={{ marginBottom: '10px' }}>
              Backlight wakes only on incoming serial telemetry.
            </div>

            <div class="field-2col">
              <div class="field">
                <label htmlFor="cfg-sd-sec">SD Log Interval (sec)</label>
                <input
                  id="cfg-sd-sec"
                  type="number"
                  min={0}
                  max={65535}
                  value={draft.sd_sec}
                  onInput={(e) =>
                    parseBoundedInt((e.target as HTMLInputElement).value, 0, 65535, (n) =>
                      setDraft({ ...draft, sd_sec: n })
                    )
                  }
                />
              </div>
              <div class="field">
                <label htmlFor="cfg-lan">LAN Access</label>
                <div class="row" style={{ gap: '8px', minHeight: '32px' }}>
                  <input
                    id="cfg-lan"
                    type="checkbox"
                    checked={draft.lan_enabled}
                    onChange={(e) => setDraft({ ...draft, lan_enabled: (e.target as HTMLInputElement).checked })}
                  />
                  <span style={{ fontSize: '13px' }}>Allow LAN</span>
                </div>
                <span class="field-hint">Binds 0.0.0.0 after host restart.</span>
              </div>
            </div>

            <div class="field-2col">
              <div class="field">
                <label htmlFor="cfg-lan-pin">LAN PIN (4-8 digits)</label>
                <input
                  id="cfg-lan-pin"
                  type="password"
                  placeholder={config.lan_pin_set ? 'PIN set (blank to keep)' : '4-8 digits'}
                  value={draft.lan_pin ?? ''}
                  onInput={(e) =>
                    setDraft({ ...draft, lan_pin: (e.target as HTMLInputElement).value || null })
                  }
                />
              </div>
              <div class="field">
                <label htmlFor="cfg-startup">Windows Startup</label>
                <div class="row" style={{ gap: '8px', minHeight: '32px' }}>
                  <input
                    id="cfg-startup"
                    type="checkbox"
                    checked={draft.run_on_startup}
                    onChange={(e) => setDraft({ ...draft, run_on_startup: (e.target as HTMLInputElement).checked })}
                  />
                  <span style={{ fontSize: '13px' }}>Run on Startup</span>
                </div>
                <span class="field-hint">Uses Task Scheduler at logon.</span>
              </div>
            </div>
          </section>
        </div>

        <div class="settings-footer" style={{ marginTop: '14px' }}>
          <div class="row">
            <button type="button" class="btn primary" onClick={save}>Save Settings</button>
            {msg && (
              <span
                role={msgIsErr ? 'alert' : 'status'}
                style={{ fontSize: '13px', color: msgIsErr ? 'var(--err)' : 'var(--ok)' }}
              >
                {msg}
              </span>
            )}
          </div>
          <span class="field-hint">Applies Serial &amp; Polling and Backlight &amp; System.</span>
        </div>
      </div>

      <section class="card">
        <div class="card-title">
          <h2 class="section-heading">Appearance</h2>
          <button
            type="button"
            class="btn"
            disabled={bgBusy}
            onClick={resetAppearance}
          >
            Reset Appearance
          </button>
        </div>

        <div class="field-2col">
          <div class="field">
            <label htmlFor="ui-theme">Theme</label>
            <select
              id="ui-theme"
              value={ui.theme}
              onChange={(e) => {
                updateAppearance({ theme: (e.target as HTMLSelectElement).value as UiTheme });
              }}
            >
              {UI_THEMES.map((t) => (
                <option key={t.id} value={t.id}>{t.label}</option>
              ))}
            </select>
          </div>
          <div class="field">
            <label htmlFor="ui-density">Table Density</label>
            <select
              id="ui-density"
              value={ui.density}
              onChange={(e) => {
                updateAppearance({ density: (e.target as HTMLSelectElement).value as UiDensity });
              }}
            >
              <option value="comfortable">Comfortable</option>
              <option value="compact">Compact</option>
            </select>
          </div>
        </div>

        <div class="field" style={{ maxWidth: '300px' }}>
          <label htmlFor="ui-corners">Corners</label>
          <select
            id="ui-corners"
            value={ui.corners}
            onChange={(e) => {
              updateAppearance({ corners: (e.target as HTMLSelectElement).value as UiCorners });
            }}
          >
            {UI_CORNERS.map((c) => (
              <option key={c.id} value={c.id}>{c.label}</option>
            ))}
          </select>
        </div>

        <div class="field">
          <label htmlFor="ui-bg-file">Custom Web UI Background</label>
          <span class="field-hint">
            Applies only to this Web UI. Does not change the ESP32 display. Accepts PNG, JPEG, WebP, BMP, or GIF up to 10 MB.
          </span>
          <div class="row" style={{ marginTop: '4px' }}>
            <input
              ref={bgInputRef}
              id="ui-bg-file"
              type="file"
              accept="image/png,image/jpeg,image/webp,image/bmp,image/gif"
              disabled={bgBusy}
              onChange={(e) => {
                const f = (e.target as HTMLInputElement).files?.[0] ?? null;
                setUiErr(null);
                setUiMsg(null);
                if (f && f.size > MAX_WEBUI_BG_BYTES) {
                  setUiErr('Image exceeds the 10 MB limit.');
                  setBgFile(null);
                  if (bgInputRef.current) bgInputRef.current.value = '';
                  return;
                }
                setBgFile(f);
              }}
              style={{ flex: '1 1 220px' }}
            />
            <button
              type="button"
              class="btn primary"
              disabled={bgBusy || !bgFile}
              onClick={uploadBg}
            >
              {bgBusy ? 'Working...' : 'Upload'}
            </button>
            <button
              type="button"
              class="btn"
              disabled={bgBusy || ui.bg_rev <= 0}
              onClick={clearBg}
            >
              Clear
            </button>
          </div>
        </div>

        <div class="field-2col" style={{ marginBottom: 0 }}>
          <div class="field" style={{ marginBottom: 0 }}>
            <label htmlFor="ui-scrim">Background Dim ({scrimDraft}%)</label>
            <input
              id="ui-scrim"
              type="range"
              min={40}
              max={95}
              value={scrimDraft}
              onInput={(e) => {
                const val = Number((e.target as HTMLInputElement).value);
                setScrimDraft(val);
                applyUiToDom({
                  theme: ui.theme,
                  density: ui.density,
                  bg_scrim: val,
                  corners: ui.corners,
                  card_opacity: opacityDraft,
                });
              }}
              onChange={(e) => {
                const val = Number((e.target as HTMLInputElement).value);
                updateAppearance({ bg_scrim: val });
              }}
            />
            <span class="field-hint">Darkens or lightens the wallpaper behind panels.</span>
          </div>
          <div class="field" style={{ marginBottom: 0 }}>
            <label htmlFor="ui-card-opacity">Box Opacity ({opacityDraft}%)</label>
            <input
              id="ui-card-opacity"
              type="range"
              min={55}
              max={100}
              value={opacityDraft}
              onInput={(e) => {
                const val = Number((e.target as HTMLInputElement).value);
                setOpacityDraft(val);
                applyUiToDom({
                  theme: ui.theme,
                  density: ui.density,
                  bg_scrim: scrimDraft,
                  corners: ui.corners,
                  card_opacity: val,
                });
              }}
              onChange={(e) => {
                const val = Number((e.target as HTMLInputElement).value);
                updateAppearance({ card_opacity: val });
              }}
            />
            <span class="field-hint">Lower values let a custom background show through panels.</span>
          </div>
        </div>

        {(uiMsg || uiErr) && (
          <div
            role={uiErr ? 'alert' : 'status'}
            style={{ marginTop: '10px', fontSize: '13px', color: uiErr ? 'var(--err)' : 'var(--ok)' }}
          >
            {uiErr ?? uiMsg}
          </div>
        )}
      </section>

      <section class="card">
        <div class="card-title">
          <h2 class="section-heading">SD Card Maintenance</h2>
          <button type="button" class="btn danger" disabled={wipingSd} onClick={wipeSdCard}>
            {wipingSd ? 'Wiping SD...' : 'Wipe SD Card'}
          </button>
        </div>
        <div class="field-hint">
          Browse and download telemetry CSVs and event logs in the Logs tab. Wiping deletes all files on the ESP32 microSD card and resets any active SD wallpaper.
        </div>
        {sdMsg && <div role="status" style={{ color: 'var(--ok)', fontSize: '13px', marginTop: '8px' }}>{sdMsg}</div>}
        {sdErr && <div role="alert" style={{ color: 'var(--err)', fontSize: '13px', marginTop: '8px' }}>{sdErr}</div>}
      </section>
    </div>
  );
}
