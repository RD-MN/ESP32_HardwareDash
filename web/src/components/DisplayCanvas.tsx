import type { JSX } from 'preact';
import { customFontCssName } from '../api';
import type { Layout, Screen3Data, Widget } from '../types';

interface Props {
  screenId: number;
  scale?: number;
  layout: Layout;
  s1Data: Record<string, string | number>;
  s2Rows: [string, string][];
  s3Data: Screen3Data;
  downHistory: number[];
  upHistory: number[];
  sparkHistories: Record<string, number[]>;
  customBgUrl?: string | null;
  onSwitchScreen?: (id: number) => void;
  // Editor hooks (only active on Screen 1 when passed)
  selectedId?: string | null;
  gridSnap?: number;
  onWidgetPointerDown?: (e: PointerEvent, w: Widget, mode: 'move' | 'resize') => void;
}

const NICE_CAPS_KBPS = [1000, 5000, 10000, 25000, 50000, 100000, 250000, 500000, 1000000, 2500000];

function pickNiceCapKbps(maxKbps: number): number {
  return NICE_CAPS_KBPS.find((c) => maxKbps <= c) ?? 10000000;
}

function formatRate(bps: number, unitPref: string): { num: string; unit: string } {
  if (unitPref === 'MB/s') {
    const mb = bps / (8 * 1024 * 1024);
    if (mb < 1) {
      return { num: Math.round(bps / (8 * 1024)).toString(), unit: 'KB/s' };
    }
    return { num: mb >= 100 ? Math.round(mb).toString() : mb.toFixed(1), unit: 'MB/s' };
  }
  const mbps = bps / 1_000_000;
  if (mbps < 1) {
    return { num: Math.round(bps / 1000).toString(), unit: 'Kbps' };
  }
  return { num: mbps >= 100 ? Math.round(mbps).toString() : mbps.toFixed(1), unit: 'Mbps' };
}

function resolveThresholdColor(w: Widget, val: number): string {
  let col = w.color ?? '#FFFFFF';
  let bestGt = -1e9;
  for (const th of w.thresholds ?? []) {
    if (val > th.gt && th.gt >= bestGt) {
      bestGt = th.gt;
      col = th.color;
    }
  }
  return col;
}

function formatWidgetText(fmt: string, val: string | number | undefined): string {
  if (val === undefined) return '--';
  if (typeof val === 'string') {
    return fmt.includes('{}') ? fmt.replace('{}', val) : val;
  }
  if (fmt.includes('{:.1}')) return fmt.replace('{:.1}', val.toFixed(1));
  if (fmt.includes('{}')) return fmt.replace('{}', Math.round(val).toString());
  return fmt;
}

function describeArc(cx: number, cy: number, r: number, startDeg: number, endDeg: number): string {
  const rad = (deg: number) => (deg * Math.PI) / 180;
  const x1 = cx + r * Math.cos(rad(startDeg));
  const y1 = cy + r * Math.sin(rad(startDeg));
  const x2 = cx + r * Math.cos(rad(endDeg));
  const y2 = cy + r * Math.sin(rad(endDeg));
  const sweep = (endDeg - startDeg + 360) % 360;
  const largeArc = sweep > 180 ? 1 : 0;
  return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${r} ${r} 0 ${largeArc} 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
}

function renderWidget(
  w: Widget,
  s1Data: Record<string, string | number>,
  sparkHistories: Record<string, number[]>
): JSX.Element {
  const raw = w.sensor && Object.hasOwn(s1Data, w.sensor) ? s1Data[w.sensor] : undefined;
  const fval = typeof raw === 'number' ? raw : parseFloat(String(raw ?? '0')) || 0;
  const col = resolveThresholdColor(w, fval);
  const min = w.min ?? 0;
  const max = w.max ?? 100;
  const pct = Math.max(0, Math.min(1, (fval - min) / Math.max(1, max - min)));

  if (w.type === 'panel') {
    return (
      <div
        style={{
          width: '100%',
          height: '100%',
          background: w.color ?? '#16181D',
          opacity: (w.opa ?? 180) / 255,
          border: `${w.border ?? 1}px solid ${w.track ?? '#515151'}`,
          borderRadius: `${w.radius ?? 8}px`,
        }}
      />
    );
  }

  if (w.type === 'arc') {
    const stroke = w.width ?? 10;
    const cx = w.w / 2;
    const cy = w.h / 2;
    const r = Math.max(4, Math.min(cx, cy) - stroke / 2);
    const totalDeg = 270;
    const endDeg = 135 + pct * totalDeg;
    return (
      <svg width={w.w} height={w.h} viewBox={`0 0 ${w.w} ${w.h}`}>
        <path
          d={describeArc(cx, cy, r, 135, 45)}
          fill="none"
          stroke={w.track ?? '#515151'}
          stroke-width={stroke}
          stroke-linecap="round"
        />
        {pct > 0.01 && (
          <path
            d={describeArc(cx, cy, r, 135, endDeg)}
            fill="none"
            stroke={col}
            stroke-width={stroke}
            stroke-linecap="round"
          />
        )}
      </svg>
    );
  }

  if (w.type === 'bar') {
    const isVert = w.vertical ?? w.h > w.w;
    return (
      <div
        style={{
          width: '100%',
          height: '100%',
          background: w.track ?? '#333A45',
          borderRadius: '4px',
          position: 'relative',
          overflow: 'hidden',
        }}
      >
        <div
          style={
            isVert
              ? {
                  position: 'absolute',
                  left: 0,
                  right: 0,
                  bottom: 0,
                  height: `${pct * 100}%`,
                  background: col,
                  borderRadius: '4px',
                }
              : {
                  position: 'absolute',
                  top: 0,
                  bottom: 0,
                  left: 0,
                  width: `${pct * 100}%`,
                  background: col,
                  borderRadius: '4px',
                }
          }
        />
      </div>
    );
  }

  if (w.type === 'sparkline') {
    const key = w.sensor ?? '';
    const pts = Object.hasOwn(sparkHistories, key) ? sparkHistories[key] : [0, 0];
    const coords = pts
      .map((v, i) => {
        const px = (i / Math.max(1, pts.length - 1)) * w.w;
        const p = Math.max(0, Math.min(1, (v - min) / Math.max(1, max - min)));
        const py = w.h - p * (w.h - 2) - 1;
        return `${px.toFixed(1)},${py.toFixed(1)}`;
      })
      .join(' ');
    return (
      <svg width={w.w} height={w.h}>
        <polyline fill="none" stroke={col} stroke-width="2" points={coords} />
      </svg>
    );
  }

  const now = new Date();
  const txt =
    w.type === 'clock'
      ? `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`
      : w.sensor
        ? formatWidgetText(w.fmt ?? '{}', raw)
        : (w.text ?? '--');

  const hasCustomFamily = Boolean(w.font_family && w.font_family !== 'montserrat');
  return (
    <div
      style={{
        width: '100%',
        height: '100%',
        color: w.type === 'clock' ? (w.color ?? '#FFFFFF') : col,
        fontFamily: hasCustomFamily ? `"${customFontCssName(w.font_family!)}", sans-serif` : undefined,
        fontSize: `${w.font ?? (w.type === 'clock' ? 36 : 14)}px`,
        fontWeight: w.bold ? 700 : hasCustomFamily ? 400 : 500,
        fontStyle: w.italic ? 'italic' : 'normal',
        lineHeight: 1.15,
        textAlign: w.align ?? (w.type === 'clock' ? 'right' : 'left'),
        whiteSpace: 'nowrap',
        overflow: 'hidden',
      }}
    >
      {txt}
    </div>
  );
}

function NetCard({
  title,
  accent,
  bps,
  peakBps,
  nic,
  unitPref,
  history,
  topY,
}: {
  title: string;
  accent: string;
  bps: number;
  peakBps: number;
  nic: string;
  unitPref: string;
  history: number[];
  topY: number;
}) {
  const kbpsHist = history.length ? history.map((b) => b / 1000) : [0];
  const maxKbps = Math.max(1000, ...kbpsHist);
  const capKbps = pickNiceCapKbps(maxKbps);
  const main = formatRate(bps, unitPref);
  const pk = formatRate(peakBps, unitPref);
  const capLabel =
    unitPref === 'MB/s'
      ? `${(capKbps / 8000).toFixed(1)} MB/s`
      : `${Math.round(capKbps / 1000)} Mbps`;

  const pts = (kbpsHist.length === 1 ? [0, kbpsHist[0]] : kbpsHist)
    .map((v, i, arr) => {
      const x = (i / Math.max(1, arr.length - 1)) * 168;
      const y = 70 - Math.min(1, v / capKbps) * 66;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');

  return (
    <div
      style={{
        position: 'absolute',
        left: '6px',
        top: `${topY}px`,
        width: '308px',
        height: '104px',
        background: '#16181D',
        border: '1px solid #262A33',
        borderRadius: '8px',
      }}
    >
      <div
        style={{
          position: 'absolute',
          left: '10px',
          top: '12px',
          width: '8px',
          height: '8px',
          borderRadius: '50%',
          background: accent,
        }}
      />
      <div style={{ position: 'absolute', left: '23px', top: '8px', fontSize: '14px', color: '#E5E7EB' }}>
        {title}
      </div>
      <div style={{ position: 'absolute', left: '10px', top: '30px', fontSize: '28px', color: '#F9FAFB', lineHeight: 1 }}>
        {main.num}
      </div>
      <div style={{ position: 'absolute', left: '90px', top: '42px', fontSize: '12px', color: '#9CA3AF' }}>
        {main.unit}
      </div>
      <div
        style={{
          position: 'absolute',
          left: '10px',
          top: '68px',
          width: '120px',
          height: '15px',
          fontSize: '12px',
          color: '#9CA3AF',
          whiteSpace: 'nowrap',
          overflow: 'hidden',
        }}
      >
        Pk {pk.num} {pk.unit}
      </div>
      <div
        style={{
          position: 'absolute',
          left: '10px',
          top: '84px',
          width: '120px',
          height: '15px',
          fontSize: '12px',
          color: '#6B7280',
          whiteSpace: 'nowrap',
          overflow: 'hidden',
          textOverflow: 'ellipsis',
        }}
      >
        {nic}
      </div>

      <div
        style={{
          position: 'absolute',
          left: '134px',
          top: '6px',
          width: '164px',
          textAlign: 'right',
          fontSize: '12px',
          color: '#6B7280',
        }}
      >
        {capLabel}
      </div>
      <div style={{ position: 'absolute', left: '134px', top: '23px', width: '164px', height: '1px', background: '#2E3440' }} />
      <svg style={{ position: 'absolute', left: '132px', top: '24px' }} width="168" height="72">
        <polyline fill="none" stroke={accent} stroke-width="2" points={pts} />
      </svg>
    </div>
  );
}

export function DisplayCanvas({
  screenId,
  scale = 1,
  layout,
  s1Data,
  s2Rows,
  s3Data,
  downHistory,
  upHistory,
  sparkHistories,
  customBgUrl,
  onSwitchScreen,
  selectedId,
  gridSnap,
  onWidgetPointerDown,
}: Props) {
  const bgUrl =
    layout.bg === 'slate'
      ? '/backgrounds/slate.jpg'
      : layout.bg === 'obsidian_gold'
        ? '/backgrounds/obsidian_gold.jpg'
        : layout.bg.startsWith('sd:')
          ? (customBgUrl ?? null)
          : null;

  return (
    <div style={{ width: `${320 * scale}px`, height: `${240 * scale}px`, position: 'relative' }}>
      <div
        class="display-frame"
        style={{
          transform: `scale(${scale})`,
          backgroundColor: screenId === 0 ? layout.bg_color : '#0D0F14',
        }}
      >
        {screenId === 0 && (
          <>
            {bgUrl && (
              <img
                src={bgUrl}
                alt=""
                draggable={false}
                style={{ position: 'absolute', inset: 0, width: '320px', height: '240px', objectFit: 'cover', pointerEvents: 'none' }}
              />
            )}
            {gridSnap && gridSnap > 0 && (
              <div
                class="grid-overlay"
                style={{ backgroundSize: `${gridSnap}px ${gridSnap}px` }}
              />
            )}
            {layout.widgets.map((w) => {
              const isSelected = selectedId === w.id;
              return (
                <div
                  key={w.id}
                  onPointerDown={(e) => onWidgetPointerDown?.(e, w, 'move')}
                  style={{
                    position: 'absolute',
                    left: `${w.x}px`,
                    top: `${w.y}px`,
                    width: `${w.w}px`,
                    height: `${w.h}px`,
                    cursor: onWidgetPointerDown ? 'move' : 'default',
                    outline: isSelected ? '1px solid #38BDF8' : 'none',
                    background: isSelected ? 'rgba(56,189,248,0.08)' : 'transparent',
                  }}
                >
                  {renderWidget(w, s1Data, sparkHistories)}
                  {isSelected && onWidgetPointerDown && (
                    <div
                      onPointerDown={(e) => {
                        e.stopPropagation();
                        onWidgetPointerDown(e, w, 'resize');
                      }}
                      style={{
                        position: 'absolute',
                        right: '-3px',
                        bottom: '-3px',
                        width: '8px',
                        height: '8px',
                        background: '#38BDF8',
                        cursor: 'nwse-resize',
                      }}
                    />
                  )}
                </div>
              );
            })}
          </>
        )}

        {screenId === 1 && (
          <div style={{ position: 'absolute', inset: 0 }}>
            <div style={{ position: 'absolute', left: '10px', top: '6px', fontSize: '12px', color: '#38BDF8', fontWeight: 600 }}>
              ALL / KEY SENSORS
            </div>
            <div style={{ position: 'absolute', left: '10px', top: '23px', width: '300px', height: '1px', background: '#262A33' }} />
            <div
              style={{
                position: 'absolute',
                left: '6px',
                top: '26px',
                width: '308px',
                height: '198px',
                overflowY: 'auto',
                display: 'flex',
                flexDirection: 'column',
                gap: '3px',
                padding: '2px',
              }}
            >
              {s2Rows.length === 0 ? (
                <div style={{ margin: 'auto', color: '#6B7280', fontSize: '13px' }}>
                  Waiting for pinned sensors...
                </div>
              ) : (
                s2Rows.map(([name, val], idx) => (
                  <div
                    key={`${name}-${idx}`}
                    style={{
                      display: 'flex',
                      justifyContent: 'space-between',
                      alignItems: 'center',
                      height: '22px',
                      flexShrink: 0,
                      padding: '2px 8px',
                      borderRadius: '4px',
                      background: '#16181D',
                      fontSize: '13px',
                    }}
                  >
                    <span style={{ color: '#9CA3AF', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', maxWidth: '185px' }}>
                      {name}
                    </span>
                    <span class="mono" style={{ color: '#F3F4F6' }}>{val}</span>
                  </div>
                ))
              )}
            </div>
          </div>
        )}

        {screenId === 2 && (
          <>
            <NetCard
              title="Download"
              accent="#38BDF8"
              bps={s3Data.down}
              peakBps={s3Data.down_pk}
              nic={s3Data.nic}
              unitPref={s3Data.unit}
              history={downHistory}
              topY={4}
            />
            <NetCard
              title="Upload"
              accent="#A855F7"
              bps={s3Data.up}
              peakBps={s3Data.up_pk}
              nic={s3Data.nic}
              unitPref={s3Data.unit}
              history={upHistory}
              topY={112}
            />
          </>
        )}

        {/* Bottom 14px page dots */}
        <div
          style={{
            position: 'absolute',
            left: '50%',
            bottom: '3px',
            transform: 'translateX(-50%)',
            display: 'flex',
            gap: '10px',
            alignItems: 'center',
            height: '12px',
          }}
        >
          {[0, 1, 2].map((id) => (
            <button
              key={id}
              type="button"
              onClick={() => onSwitchScreen?.(id)}
              title={`Screen ${id + 1}`}
              style={{
                width: id === screenId ? '14px' : '6px',
                height: '6px',
                borderRadius: '999px',
                border: 'none',
                padding: 0,
                cursor: onSwitchScreen ? 'pointer' : 'default',
                background: id === screenId ? '#38BDF8' : 'rgba(107,114,128,0.75)',
              }}
            />
          ))}
        </div>
      </div>
    </div>
  );
}
