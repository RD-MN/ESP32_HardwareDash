import { useEffect, useRef, useState } from 'preact/hooks';
import { DisplayCanvas } from '../components/DisplayCanvas';
import type { DeviceStatus, Layout, Screen3Data } from '../types';

interface Props {
  device: DeviceStatus;
  layout: Layout;
  s1Data: Record<string, string | number>;
  s2Rows: [string, string][];
  s3Data: Screen3Data;
  downHistory: number[];
  upHistory: number[];
  sparkHistories: Record<string, number[]>;
  customBgUrl?: string | null;
  onSwitchScreen: (id: number) => void;
}

const SCREEN_NAMES = ['Screen 1 · Main Dashboard', 'Screen 2 · All/Key Sensors', 'Screen 3 · Network'];

export function MirrorTab({
  device,
  layout,
  s1Data,
  s2Rows,
  s3Data,
  downHistory,
  upHistory,
  sparkHistories,
  customBgUrl,
  onSwitchScreen,
}: Props) {
  const [scale, setScale] = useState<number>(2);
  const [hostWidth, setHostWidth] = useState<number>(640);
  const hostRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = hostRef.current;
    if (!el) return;
    let rafId: number | null = null;
    const measure = () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        if (el.clientWidth > 0) setHostWidth(el.clientWidth);
      });
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
      ro.disconnect();
    };
  }, []);

  const effectiveScale = Math.max(0.5, Math.min(scale, hostWidth / 320));

  return (
    <div class="glass-card">
      <div class="card-title">
        <span>Live ESP32 Display Mirror (1:1 Logical 320×240)</span>
        <div class="row">
          {[1, 2, 3].map((s) => (
            <button
              key={s}
              type="button"
              class={`btn ${scale === s ? 'primary' : ''}`}
              onClick={() => setScale(s)}
            >
              {s}×
            </button>
          ))}
        </div>
      </div>

      <div class="row" style={{ marginBottom: '14px' }}>
        {SCREEN_NAMES.map((label, id) => (
          <button
            key={id}
            type="button"
            class={`btn ${device.active_screen === id ? 'primary' : ''}`}
            onClick={() => onSwitchScreen(id)}
          >
            {label}
          </button>
        ))}
      </div>

      <div style={{ display: 'flex', flexWrap: 'wrap', gap: '20px', alignItems: 'flex-start' }}>
        <div
          ref={hostRef}
          class="canvas-host"
          style={{ flex: '0 1 auto', width: '100%', maxWidth: `${320 * scale}px` }}
        >
          <DisplayCanvas
            screenId={device.active_screen}
            scale={effectiveScale}
            layout={layout}
            s1Data={s1Data}
            s2Rows={s2Rows}
            s3Data={s3Data}
            downHistory={downHistory}
            upHistory={upHistory}
            sparkHistories={sparkHistories}
            customBgUrl={customBgUrl}
            onSwitchScreen={onSwitchScreen}
          />
        </div>

        <div style={{ minWidth: '240px', flex: '1 1 240px' }}>
          <div class="pill" style={{ marginBottom: '10px', width: '100%', justifyContent: 'space-between' }}>
            <span>Serial Port</span>
            <span class="mono">{device.port ?? 'Searching...'}</span>
          </div>
          <div class="pill" style={{ marginBottom: '10px', width: '100%', justifyContent: 'space-between' }}>
            <span>Firmware</span>
            <span class="mono">{device.fw ?? '--'} ({device.board ?? 'CYD'})</span>
          </div>
          <div class="pill" style={{ marginBottom: '10px', width: '100%', justifyContent: 'space-between' }}>
            <span>SD Card Ring Logger</span>
            <span class="mono">{device.sd_ok ? `Ready (${device.sd_mb} MB used)` : 'Not detected'}</span>
          </div>
          <div class="pill" style={{ width: '100%', justifyContent: 'space-between' }}>
            <span>Layout Version</span>
            <span class="mono">v{layout.ver} ({layout.widgets.length}/24 widgets)</span>
          </div>
        </div>
      </div>
    </div>
  );
}
