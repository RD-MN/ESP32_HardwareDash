import { useEffect, useRef, useState } from 'preact/hooks';
import { api } from '../api';
import type { AppConfig, HardwareNode, PinnedSensor } from '../types';

interface Props {
  config: AppConfig;
  liveValues: Record<string, number>;
  onSubscribeAll: (en: boolean) => void;
  onSaveConfig: (cfg: AppConfig) => Promise<void>;
}

function hwSortRank(hwType: string): number {
  if (hwType === 'Cpu') return 0;
  if (hwType.startsWith('Gpu')) return 1;
  if (hwType === 'Memory') return 2;
  if (hwType === 'Motherboard') return 3;
  if (hwType === 'Network') return 4;
  if (hwType === 'Storage') return 5;
  return 6;
}

export function SensorsTab({ config, liveValues, onSubscribeAll, onSaveConfig }: Props) {
  const [tree, setTree] = useState<HardwareNode[]>([]);
  const [search, setSearch] = useState('');
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [actionErr, setActionErr] = useState<string | null>(null);
  const statsRef = useRef<Record<string, { min: number; max: number }>>(Object.create(null));

  useEffect(() => {
    onSubscribeAll(true);
    let active = true;
    const load = async () => {
      try {
        const nodes = await api.sensors();
        if (active) setTree(nodes);
      } catch {
        // ignore transient errors
      }
    };
    load();
    const timer = window.setInterval(load, 1500);
    return () => {
      active = false;
      window.clearInterval(timer);
      onSubscribeAll(false);
    };
  }, [onSubscribeAll]);

  for (const [k, v] of Object.entries(liveValues)) {
    if (!Object.hasOwn(statsRef.current, k)) {
      statsRef.current[k] = { min: v, max: v };
    } else {
      const cur = statsRef.current[k];
      if (v < cur.min) cur.min = v;
      if (v > cur.max) cur.max = v;
    }
  }

  const pinnedSet = new Set(config.pinned_sensors.map((p) => p.key));
  const q = search.trim().toLowerCase();

  const togglePin = async (key: string, label: string, unit: string) => {
    setActionErr(null);
    let next: PinnedSensor[];
    if (pinnedSet.has(key)) {
      next = config.pinned_sensors.filter((p) => p.key !== key);
    } else {
      if (config.pinned_sensors.length >= 24) {
        setActionErr('Screen 2 supports up to 24 pinned sensors.');
        return;
      }
      next = [...config.pinned_sensors, { key, label, unit }];
    }
    try {
      await onSaveConfig({ ...config, pinned_sensors: next });
    } catch (err) {
      setActionErr(err instanceof Error ? err.message : 'Failed to update pinned sensors');
    }
  };

  const copyKey = async (key: string) => {
    setActionErr(null);
    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error('Clipboard unavailable in this browser context');
      }
      await navigator.clipboard.writeText(key);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 1200);
    } catch (err) {
      setActionErr(err instanceof Error ? err.message : 'Failed to copy sensor key');
    }
  };

  return (
    <div class="card">
      <div class="card-title">
        <h1 class="card-heading">Hardware Sensors</h1>
        <div class="row">
          {actionErr && (
            <span role="alert" class="pill" style={{ color: 'var(--err)' }}>{actionErr}</span>
          )}
          <span class="pill">Pinned: {config.pinned_sensors.length}/24</span>
          <label htmlFor="sensor-filter" class="visually-hidden">Filter sensors</label>
          <input
            id="sensor-filter"
            type="search"
            placeholder="Filter sensors..."
            value={search}
            onInput={(e) => setSearch((e.target as HTMLInputElement).value)}
            style={{ flex: '1 1 180px', maxWidth: '260px', width: '100%' }}
          />
        </div>
      </div>

      {tree.length === 0 ? (
        <div style={{ padding: '24px', color: 'var(--muted)', textAlign: 'center', fontSize: '13.5px' }}>
          Waiting for sensor data. Run the host as Administrator for CPU temperatures and power readings.
        </div>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
          {[...tree]
            .sort((a, b) => hwSortRank(a.hw_type) - hwSortRank(b.hw_type) || a.hw.localeCompare(b.hw))
            .map((node) => {
              const sensors = node.sensors.filter(
                (s) =>
                  !q ||
                  node.hw.toLowerCase().includes(q) ||
                  s.name.toLowerCase().includes(q) ||
                  s.key.toLowerCase().includes(q)
              );
              if (sensors.length === 0) return null;

              return (
                <details key={`${node.hw_type}:${node.hw}`} open class="card-inset">
                  <summary style={{ cursor: 'pointer', fontWeight: 700, fontSize: '13.5px', padding: '4px 0' }}>
                    {node.hw} <span class="muted" style={{ fontWeight: 500 }}>({node.hw_type})</span>
                  </summary>
                  <div class="table-scroll">
                    <table class="sensor-table sensors-list-table">
                      <thead>
                        <tr>
                          <th scope="col">Sensor</th>
                          <th scope="col">Type</th>
                          <th scope="col">Value</th>
                          <th scope="col">Min / Max</th>
                          <th scope="col">Actions</th>
                        </tr>
                      </thead>
                      <tbody>
                        {sensors.map((s) => {
                          const val = Object.hasOwn(liveValues, s.key) ? liveValues[s.key] : s.val;
                          const st = Object.hasOwn(statsRef.current, s.key)
                            ? statsRef.current[s.key]
                            : { min: val, max: val };
                          const isPinned = pinnedSet.has(s.key);
                          return (
                            <tr key={s.key}>
                              <td class="sensor-cell-name">
                                <div>{s.name}</div>
                                <div class="mono muted sensor-key">{s.key}</div>
                              </td>
                              <td class="muted sensor-cell-type">{s.type}</td>
                              <td class="mono sensor-cell-val" style={{ fontWeight: 700, whiteSpace: 'nowrap' }}>
                                {val} {s.unit}
                              </td>
                              <td class="mono muted sensor-cell-minmax" style={{ fontSize: '12px', whiteSpace: 'nowrap' }}>
                                {st.min} / {st.max}
                              </td>
                              <td class="sensor-cell-actions">
                                <div class="row" style={{ gap: '6px' }}>
                                  <button
                                    type="button"
                                    class={`btn ${isPinned ? 'primary' : ''}`}
                                    aria-pressed={isPinned}
                                    aria-label={`${isPinned ? 'Unpin' : 'Pin'} ${s.name} (${node.hw})`}
                                    onClick={() => togglePin(s.key, s.name, s.unit)}
                                  >
                                    {isPinned ? 'Pinned' : 'Pin'}
                                  </button>
                                  <button
                                    type="button"
                                    class="btn"
                                    aria-label={`Copy key for ${s.name} (${node.hw})`}
                                    onClick={() => copyKey(s.key)}
                                  >
                                    {copiedKey === s.key ? 'Copied' : 'Copy Key'}
                                  </button>
                                </div>
                              </td>
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>
                </details>
              );
            })}
        </div>
      )}
    </div>
  );
}
