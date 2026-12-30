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

const SCREEN_NAMES = ['Screen 1: Dashboard', 'Screen 2: Sensors', 'Screen 3: Network'];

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
    <div class="card">
      <div class="card-title">
        <div class="row" style={{ gap: '8px' }}>
          <h1 class="card-heading">Display Mirror</h1>
          <span class="field-hint">320×240</span>
        </div>
        <div class="row" role="group" aria-label="Mirror scale">
          {[1, 2, 3].map((s) => (
            <button
              key={s}
              type="button"
              class={`btn ${scale === s ? 'primary' : ''}`}
              aria-pressed={scale === s}
              onClick={() => setScale(s)}
            >
              {s}×
            </button>
          ))}
        </div>
      </div>

      <div class="row" role="group" aria-label="Active ESP32 screen" style={{ marginBottom: '14px' }}>
        {SCREEN_NAMES.map((label, id) => (
          <button
            key={id}
            type="button"
            class={`btn ${device.active_screen === id ? 'primary' : ''}`}
            aria-pressed={device.active_screen === id}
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
          <dl class="spec-list">
            <dt>Serial Port</dt>
            <dd class="mono">{device.port ?? 'Searching...'}</dd>
            <dt>Firmware</dt>
            <dd class="mono">{device.fw ?? '--'} ({device.board ?? 'CYD'})</dd>
            <dt>SD Card</dt>
            <dd class="mono">{device.sd_ok ? `Ready (${device.sd_mb} MB used)` : 'Not detected'}</dd>
            <dt>Layout</dt>
            <dd class="mono">v{layout.ver} ({layout.widgets.length}/24 widgets)</dd>
          </dl>
        </div>
      </div>
    </div>
  );
}
