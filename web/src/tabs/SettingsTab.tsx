import { useEffect, useState } from 'preact/hooks';
import { api, UnauthorizedError } from '../api';
import type { AppConfig, PortInfo, SdFileEntry } from '../types';

interface Props {
  config: AppConfig;
  ports: PortInfo[];
  nics: string[];
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
  onSdWiped: (layout?: AppConfig['layout'] | null) => void;
}

export function SettingsTab({ config, ports, nics, onSaveConfig, onSdWiped }: Props) {
  const [draft, setDraft] = useState<AppConfig>(config);
  const [logs, setLogs] = useState<SdFileEntry[]>([]);
  const [logsErr, setLogsErr] = useState<string | null>(null);
  const [logsMsg, setLogsMsg] = useState<string | null>(null);
  const [loadingLogs, setLoadingLogs] = useState(false);
  const [wipingSd, setWipingSd] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);

  useEffect(() => {
    setDraft(config);
  }, [config]);

  const parseBoundedInt = (raw: string, min: number, max: number, onValid: (n: number) => void) => {
    if (raw.trim() === '') return;
    const n = Math.trunc(Number(raw));
    if (Number.isFinite(n)) onValid(Math.max(min, Math.min(max, n)));
  };

  const save = async () => {
    setMsg(null);
    const pin = (draft.lan_pin ?? '').trim();
    if (pin && !/^\d{4,8}$/.test(pin)) {
      setMsg('LAN PIN must be 4–8 digits');
      return;
    }
    if (draft.lan_enabled && !pin && !config.lan_pin_set) {
      setMsg('LAN PIN (4–8 digits) is required when Allow LAN is enabled');
      return;
    }
    try {
      await onSaveConfig({ ...draft, lan_pin: pin ? pin : null });
      setMsg('Settings saved & synced');
    } catch (err) {
      setMsg(err instanceof Error ? err.message : 'Save failed');
    }
  };

  const refreshSdLogs = async () => {
    setLoadingLogs(true);
    setLogsErr(null);
    setLogsMsg(null);
    try {
      setLogs(await api.sdLogs());
    } catch (err) {
      if (!(err instanceof UnauthorizedError)) {
        setLogsErr(err instanceof Error ? err.message : 'Failed to list SD logs');
      }
    } finally {
      setLoadingLogs(false);
    }
  };

  const downloadSdLog = async (name: string) => {
    setLogsErr(null);
    try {
      await api.sdDownloadFile(name);
    } catch (err) {
      if (!(err instanceof UnauthorizedError)) {
        setLogsErr(err instanceof Error ? err.message : 'Failed to download SD log');
      }
    }
  };

  const wipeSdCard = async () => {
    if (!window.confirm('Delete all files on the ESP32 microSD card?')) return;
    setWipingSd(true);
    setLogsErr(null);
    setLogsMsg(null);
    try {
      const res = await api.sdWipe();
      onSdWiped(res.layout);
      setLogsMsg('SD card wiped and fresh logs initialized');
      try {
        setLogs(await api.sdLogs());
      } catch {
        // ignore list refresh failure
      }
    } catch (err) {
      if (!(err instanceof UnauthorizedError)) {
        setLogsErr(err instanceof Error ? err.message : 'Failed to wipe SD card');
      }
    } finally {
      setWipingSd(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '16px' }}>
      <div class="settings-grid">
        <div class="glass-card">
          <div class="card-title">Serial & Sensor Polling</div>
          <div class="field">
            <label>COM Port</label>
            <select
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
                  {p.name} — {p.desc}
                </option>
              ))}
            </select>
          </div>
          <div class="field-2col">
            <div class="field">
              <label>Baud Rate</label>
              <select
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
              <label>Poll Interval</label>
              <select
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
              <label>Network Adapter (Screen 3)</label>
              <select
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
              <label>Network Unit</label>
              <select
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
        </div>

        <div class="glass-card">
          <div class="card-title">Backlight (Strictly Serial-Driven) & System</div>
          <div class="field-2col">
            <div class="field">
              <label>Dim Timeout (sec)</label>
              <input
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
              <label>Off Timeout (sec)</label>
              <input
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
              <label>Active Brightness ({draft.bri}%)</label>
              <input
                type="range"
                min={10}
                max={100}
                value={draft.bri}
                onInput={(e) => setDraft({ ...draft, bri: Number((e.target as HTMLInputElement).value) })}
              />
            </div>
            <div class="field">
              <label>Dim Brightness ({draft.dim_bri}%)</label>
              <input
                type="range"
                min={5}
                max={60}
                value={draft.dim_bri}
                onInput={(e) => setDraft({ ...draft, dim_bri: Number((e.target as HTMLInputElement).value) })}
              />
            </div>
          </div>

          <div class="field-2col">
            <div class="field">
              <label>SD Log Interval (sec)</label>
              <input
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
              <label>LAN Access (0.0.0.0, requires restart)</label>
              <label class="row" style={{ fontSize: '13px', color: 'var(--text)' }}>
                <input
                  type="checkbox"
                  checked={draft.lan_enabled}
                  onChange={(e) => setDraft({ ...draft, lan_enabled: (e.target as HTMLInputElement).checked })}
                />
                Allow LAN
              </label>
            </div>
          </div>

          <div class="field-2col">
            <div class="field">
              <label>LAN PIN (4–8 digits)</label>
              <input
                type="password"
                placeholder={config.lan_pin_set ? 'PIN set (blank to keep)' : '4–8 digits (for LAN)'}
                value={draft.lan_pin ?? ''}
                onInput={(e) =>
                  setDraft({ ...draft, lan_pin: (e.target as HTMLInputElement).value || null })
                }
              />
            </div>
            <div class="field">
              <label>Windows Logon Autostart (UAC-free)</label>
              <label class="row" style={{ fontSize: '13px', color: 'var(--text)' }}>
                <input
                  type="checkbox"
                  checked={draft.run_on_startup}
                  onChange={(e) => setDraft({ ...draft, run_on_startup: (e.target as HTMLInputElement).checked })}
                />
                Run on Startup
              </label>
            </div>
          </div>

          <div class="row" style={{ marginTop: '8px' }}>
            <button type="button" class="btn primary" onClick={save}>Save Settings</button>
            {msg && <span class="pill">{msg}</span>}
          </div>
        </div>
      </div>

      <div class="glass-card">
        <div class="card-title">
          <span>ESP32 SD Card Ring Logs</span>
          <div class="row">
            <button type="button" class="btn" disabled={loadingLogs || wipingSd} onClick={refreshSdLogs}>
              {loadingLogs ? 'Reading SD...' : 'List SD Logs'}
            </button>
            <button type="button" class="btn danger" disabled={loadingLogs || wipingSd} onClick={wipeSdCard}>
              {wipingSd ? 'Wiping SD...' : 'Wipe SD Card'}
            </button>
          </div>
        </div>
        {logsMsg && <div style={{ color: 'var(--green)', fontSize: '13px', marginBottom: '8px' }}>{logsMsg}</div>}
        {logsErr && <div style={{ color: 'var(--red)', fontSize: '13px', marginBottom: '8px' }}>{logsErr}</div>}
        {logs.length === 0 ? (
          <div style={{ color: 'var(--muted)', fontSize: '13px' }}>
            Click "List SD Logs" to inspect circular log chunks stored on the ESP32 microSD card.
          </div>
        ) : (
          <div class="table-scroll">
          <table class="sensor-table">
            <thead>
              <tr>
                <th>Filename</th>
                <th>Size</th>
                <th>Download</th>
              </tr>
            </thead>
            <tbody>
              {logs.map((f) => (
                <tr key={f.n}>
                  <td class="mono" style={{ whiteSpace: 'nowrap' }}>{f.n}</td>
                  <td class="mono" style={{ whiteSpace: 'nowrap' }}>{(f.b / 1024).toFixed(1)} KB</td>
                  <td>
                    <button type="button" class="btn" onClick={() => downloadSdLog(f.n)}>
                      {f.n.endsWith('.csv') ? 'Download CSV' : 'Download Log'}
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          </div>
        )}
      </div>
    </div>
  );
}
