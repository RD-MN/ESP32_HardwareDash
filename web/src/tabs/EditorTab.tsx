import { useEffect, useRef, useState } from 'preact/hooks';
import { api, ensureWidgetFontsLoaded } from '../api';
import { DisplayCanvas } from '../components/DisplayCanvas';
import { SensorPicker } from '../components/SensorPicker';
import {
  buildFmt,
  parseFmt,
  previewFmt,
  suggestFormatForSensor,
  suggestRangeForSensor,
  UNIT_CHIPS,
} from '../utils/formatBuilder';
import type {
  BgItem,
  BgPreset,
  FontFamilyItem,
  FontSize,
  HardwareNode,
  Layout,
  Screen3Data,
  SlotMapping,
  TextAlign,
  Widget,
  WidgetType,
} from '../types';

interface Props {
  layout: Layout;
  layoutRev: number;
  s1Data: Record<string, string | number>;
  liveValues: Record<string, number>;
  slotMappings: Record<string, SlotMapping>;
  s3Data: Screen3Data;
  sparkHistories: Record<string, number[]>;
  fonts: FontFamilyItem[];
  customBgUrl?: string | null;
  sdOk: boolean;
  connected: boolean;
  onSubscribeAll: (en: boolean) => void;
  onBgChanged: () => void;
  onLayoutReplaced: (layout?: Layout | null) => void;
  onLivePreview: (layout: Layout) => void;
  onSaveLayout: (layout: Layout) => Promise<void>;
  onResetLayout: () => Promise<void>;
}

const FONT_SIZES: FontSize[] = [12, 14, 16, 18, 20, 22, 24, 28, 32, 36];

const WIDGET_LABELS: Record<WidgetType, string> = {
  label: 'Label',
  arc: 'Arc',
  bar: 'Bar',
  sparkline: 'Sparkline',
  clock: 'Clock',
  panel: 'Panel',
};

function clamp(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, v));
}

function snap(v: number, grid: number): number {
  return grid > 1 ? Math.round(v / grid) * grid : Math.round(v);
}

function IntInput({
  id,
  value,
  min,
  max,
  placeholder,
  resetKey,
  onCommit,
}: {
  id?: string;
  value: number;
  min?: number;
  max?: number;
  placeholder?: string;
  resetKey?: string | null;
  onCommit: (n: number) => void;
}) {
  const [text, setText] = useState(String(value));
  const [focused, setFocused] = useState(false);

  useEffect(() => {
    if (!focused) setText(String(value));
  }, [value, focused, resetKey]);

  return (
    <input
      id={id}
      type="number"
      step={1}
      min={min}
      max={max}
      placeholder={placeholder}
      value={text}
      onFocus={() => setFocused(true)}
      onBlur={() => {
        setFocused(false);
        const raw = text.trim();
        const n = raw === '' ? NaN : Number(raw);
        if (Number.isFinite(n)) {
          let next = Math.round(n);
          if (min !== undefined) next = Math.max(min, next);
          if (max !== undefined) next = Math.min(max, next);
          setText(String(next));
          onCommit(next);
        } else {
          setText(String(value));
        }
      }}
      onInput={(e) => {
        const raw = (e.target as HTMLInputElement).value;
        setText(raw);
        if (raw.trim() === '') return;
        const n = Number(raw);
        if (Number.isFinite(n)) {
          let next = Math.round(n);
          if (min !== undefined) next = Math.max(min, next);
          if (max !== undefined) next = Math.min(max, next);
          onCommit(next);
        }
      }}
    />
  );
}

function isRangeInvalid(w: Widget): boolean {
  if (w.type !== 'arc' && w.type !== 'bar' && w.type !== 'sparkline') return false;
  return (w.min ?? 0) >= (w.max ?? 100);
}

export function EditorTab({
  layout,
  layoutRev,
  s1Data,
  liveValues,
  slotMappings,
  s3Data,
  sparkHistories,
  fonts,
  customBgUrl,
  sdOk,
  connected,
  onSubscribeAll,
  onBgChanged,
  onLayoutReplaced,
  onLivePreview,
  onSaveLayout,
  onResetLayout,
}: Props) {
  const [draft, setDraft] = useState<Layout>(layout);
  const [sensorTree, setSensorTree] = useState<HardwareNode[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(layout.widgets[0]?.id ?? null);
  const [gridSnap, setGridSnap] = useState<number>(4);
  const [saving, setSaving] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [showRawFmt, setShowRawFmt] = useState(false);
  const [customSizeMode, setCustomSizeMode] = useState(false);
  const [sdBgs, setSdBgs] = useState<BgItem[]>([]);
  const [bgFile, setBgFile] = useState<File | null>(null);
  const [bgName, setBgName] = useState('');
  const [bgFit, setBgFit] = useState<'cover' | 'contain'>('cover');
  const [bgBusy, setBgBusy] = useState(false);
  const [bgMsg, setBgMsg] = useState<string | null>(null);
  const [hostWidth, setHostWidth] = useState<number>(640);
  const canvasHostRef = useRef<HTMLDivElement>(null);
  const bgFileInputRef = useRef<HTMLInputElement>(null);
  const debounceRef = useRef<number | null>(null);
  const dragCleanupRef = useRef<(() => void) | null>(null);
  const idCounterRef = useRef<number>(0);

  useEffect(() => {
    const el = canvasHostRef.current;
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

  useEffect(() => {
    return () => {
      if (debounceRef.current !== null) clearTimeout(debounceRef.current);
      dragCleanupRef.current?.();
      dragCleanupRef.current = null;
    };
  }, []);

  useEffect(() => {
    setCustomSizeMode(false);
  }, [selectedId]);

  useEffect(() => {
    onSubscribeAll(true);
    let active = true;
    const load = async () => {
      try {
        const nodes = await api.sensors();
        if (active) setSensorTree(nodes);
      } catch {
        // ignore transient errors
      }
    };
    load();
    const timer = window.setInterval(load, 2000);
    return () => {
      active = false;
      window.clearInterval(timer);
      onSubscribeAll(false);
    };
  }, [onSubscribeAll]);

  useEffect(() => {
    ensureWidgetFontsLoaded(draft.widgets, fonts);
  }, [draft.widgets, fonts]);

  const refreshSdBgs = async () => {
    try {
      const res = await api.listBackgrounds();
      setSdBgs(res.items);
    } catch {
      // ignore background listing failures while offline
    }
  };

  useEffect(() => {
    if (connected) {
      refreshSdBgs();
    } else {
      setSdBgs([]);
    }
  }, [connected, sdOk]);

  const handleUploadBg = async () => {
    if (!bgFile) {
      setBgMsg('Select an image file first');
      return;
    }
    const desiredName = (bgName.trim() || bgFile.name.replace(/\.[^.]+$/, '')).trim();
    if (!desiredName) {
      setBgMsg('Enter a background name');
      return;
    }
    setBgBusy(true);
    setBgMsg('Converting & uploading (~5s)...');
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result ?? ''));
        reader.onerror = () => reject(new Error('Failed to read image file'));
        reader.readAsDataURL(bgFile);
      });
      const comma = dataUrl.indexOf(',');
      const data_b64 = comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl;
      const res = await api.uploadBackground({
        name: desiredName,
        fit: bgFit,
        bg_color: draft.bg_color,
        data_b64,
      });
      await refreshSdBgs();
      setBgFile(null);
      setBgName('');
      if (bgFileInputRef.current) bgFileInputRef.current.value = '';
      onBgChanged();
      pushDraft({ ...draft, bg: `sd:${res.name}` });
      setBgMsg(`Uploaded "${res.name}". Click Save to ESP32 to keep it.`);
    } catch (err) {
      setBgMsg(err instanceof Error ? err.message : 'Upload failed');
    } finally {
      setBgBusy(false);
    }
  };

  const handleDeleteBg = async () => {
    if (!draft.bg.startsWith('sd:')) return;
    const name = draft.bg.slice(3);
    if (!window.confirm(`Delete SD background "${name}"?`)) return;
    setBgBusy(true);
    setBgMsg(null);
    try {
      const res = await api.deleteBackground(name);
      await refreshSdBgs();
      if (res.layout) {
        onLayoutReplaced(res.layout);
      } else {
        onBgChanged();
        pushDraft({ ...draft, bg: 'obsidian_gold' });
      }
      setBgMsg(`Deleted "${name}"`);
    } catch (err) {
      setBgMsg(err instanceof Error ? err.message : 'Delete failed');
    } finally {
      setBgBusy(false);
    }
  };

  const canvasScale = Math.max(0.5, Math.min(2, hostWidth / 320));

  useEffect(() => {
    // Sync draft only when host-authoritative layout revision changes (load / save / reset)
    if (debounceRef.current !== null) {
      clearTimeout(debounceRef.current);
      debounceRef.current = null;
    }
    setDraft(layout);
    setSelectedId((prev) =>
      prev && layout.widgets.some((w) => w.id === prev) ? prev : (layout.widgets[0]?.id ?? null)
    );
  }, [layoutRev]);

  const schedulePreview = (next: Layout) => {
    if (debounceRef.current !== null) clearTimeout(debounceRef.current);
    if (next.widgets.some(isRangeInvalid)) {
      debounceRef.current = null;
      return;
    }
    debounceRef.current = window.setTimeout(() => {
      debounceRef.current = null;
      onLivePreview(next);
    }, 150);
  };

  const pushDraft = (next: Layout) => {
    setDraft(next);
    schedulePreview(next);
  };

  const hasInvalidRange = draft.widgets.some(isRangeInvalid);
  const selected = draft.widgets.find((w) => w.id === selectedId) ?? null;

  const updateWidget = (id: string, patch: Partial<Widget>) => {
    setDraft((prev) => {
      const nextWidgets = prev.widgets.map((w) => {
        if (w.id !== id) return w;
        const merged = { ...w, ...patch };
        merged.w = clamp(merged.w, 8, 320);
        merged.h = clamp(merged.h, 8, 226);
        merged.x = clamp(merged.x, 0, 320 - merged.w);
        merged.y = clamp(merged.y, 0, 226 - merged.h);
        return merged;
      });
      const next = { ...prev, widgets: nextWidgets };
      schedulePreview(next);
      return next;
    });
  };

  const onPointerDown = (e: PointerEvent, w: Widget, mode: 'move' | 'resize') => {
    e.preventDefault();
    dragCleanupRef.current?.();
    setSelectedId(w.id);
    const startX = e.clientX;
    const startY = e.clientY;
    const origX = w.x;
    const origY = w.y;
    const origW = w.w;
    const origH = w.h;
    const scale = canvasScale;

    const onMove = (ev: PointerEvent) => {
      const dx = (ev.clientX - startX) / scale;
      const dy = (ev.clientY - startY) / scale;
      if (mode === 'move') {
        const nx = clamp(snap(origX + dx, gridSnap), 0, 320 - origW);
        const ny = clamp(snap(origY + dy, gridSnap), 0, 226 - origH);
        updateWidget(w.id, { x: nx, y: ny });
      } else {
        const nw = clamp(snap(origW + dx, gridSnap), 10, 320 - origX);
        const nh = clamp(snap(origH + dy, gridSnap), 10, 226 - origY);
        updateWidget(w.id, { w: nw, h: nh });
      }
    };

    const cleanup = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', cleanup);
      window.removeEventListener('pointercancel', cleanup);
      if (dragCleanupRef.current === cleanup) dragCleanupRef.current = null;
    };

    dragCleanupRef.current = cleanup;
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', cleanup);
    window.addEventListener('pointercancel', cleanup);
  };

  const uniqueWidgetId = (type: WidgetType, existing: Widget[]): string => {
    let candidate = '';
    do {
      idCounterRef.current += 1;
      const suffix =
        typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
          ? crypto.randomUUID().slice(0, 8)
          : `${Date.now().toString(36)}_${idCounterRef.current}`;
      candidate = `w_${type}_${suffix}`;
    } while (existing.some((w) => w.id === candidate));
    return candidate;
  };

  const addWidget = (type: WidgetType) => {
    if (draft.widgets.length >= 24) {
      setStatusMsg('Max 24 widgets reached');
      return;
    }
    const id = uniqueWidgetId(type, draft.widgets);
    const base: Widget = {
      id,
      type,
      x: 20,
      y: 20,
      w: type === 'arc' ? 76 : type === 'bar' ? 90 : type === 'panel' ? 120 : 96,
      h: type === 'arc' ? 76 : type === 'bar' ? 12 : type === 'sparkline' ? 40 : type === 'clock' ? 38 : 22,
      color: '#38BDF8',
      track: '#333A45',
      ...(type === 'label' ? { sensor: 'cpu_temp', fmt: '{:.1}°C', font: 14 as FontSize, align: 'left' as TextAlign } : {}),
      ...(type === 'arc' || type === 'bar' || type === 'sparkline' ? { sensor: 'cpu_percent', min: 0, max: 100, width: 10 } : {}),
      ...(type === 'clock' ? { font: 36 as FontSize, align: 'right' as TextAlign } : {}),
      ...(type === 'panel' ? { color: '#16181D', opa: 190, border: 1, radius: 8 } : {}),
    };
    const next = { ...draft, ver: draft.ver + 1, widgets: [...draft.widgets, base] };
    setSelectedId(id);
    pushDraft(next);
  };

  const deleteSelected = () => {
    if (!selected) return;
    const remaining = draft.widgets.filter((w) => w.id !== selected.id);
    setSelectedId(remaining[0]?.id ?? null);
    pushDraft({ ...draft, ver: draft.ver + 1, widgets: remaining });
  };

  const handleReset = async () => {
    if (debounceRef.current !== null) {
      clearTimeout(debounceRef.current);
      debounceRef.current = null;
    }
    setSaving(true);
    setStatusMsg(null);
    try {
      await onResetLayout();
      setStatusMsg('Reset to default layout');
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : 'Reset failed');
    } finally {
      setSaving(false);
    }
  };

  const saveToDevice = async () => {
    if (hasInvalidRange) {
      setStatusMsg('Fix widget Min/Max (Min must be < Max) before saving');
      return;
    }
    if (debounceRef.current !== null) {
      clearTimeout(debounceRef.current);
      debounceRef.current = null;
    }
    setSaving(true);
    setStatusMsg(null);
    try {
      const saved = { ...draft, ver: draft.ver + 1 };
      await onSaveLayout(saved);
      setDraft(saved);
      setStatusMsg('Saved to ESP32 flash');
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : 'Save failed');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div class="editor-grid">
      <div class="card">
        <div class="card-title">
          <h1 class="card-heading">Screen 1 Editor ({draft.widgets.length}/24)</h1>
          <div class="row">
            <label htmlFor="ed-grid-snap" style={{ fontSize: '12px', color: 'var(--muted)' }}>
              Grid:
              <select
                id="ed-grid-snap"
                value={gridSnap}
                onChange={(e) => setGridSnap(Number((e.target as HTMLSelectElement).value))}
                style={{ marginLeft: '6px' }}
              >
                <option value={1}>Off</option>
                <option value={4}>4 px</option>
                <option value={8}>8 px</option>
              </select>
            </label>
            <button type="button" class="btn" disabled={saving} onClick={handleReset}>Reset Default</button>
            <button type="button" class="btn primary" disabled={saving || hasInvalidRange} onClick={saveToDevice}>
              {saving ? 'Saving...' : 'Save to ESP32'}
            </button>
          </div>
        </div>

        <div class="row" style={{ marginBottom: '12px' }}>
          {(['label', 'arc', 'bar', 'sparkline', 'clock', 'panel'] as WidgetType[]).map((t) => (
            <button key={t} type="button" class="btn" onClick={() => addWidget(t)}>
              + {WIDGET_LABELS[t]}
            </button>
          ))}
          {statusMsg && <span role="status" class="pill">{statusMsg}</span>}
        </div>

        <div ref={canvasHostRef} class="canvas-host" style={{ maxWidth: '640px' }}>
          <DisplayCanvas
            screenId={0}
            scale={canvasScale}
            layout={draft}
            s1Data={s1Data}
            s2Rows={[]}
            s3Data={s3Data}
            downHistory={[]}
            upHistory={[]}
            sparkHistories={sparkHistories}
            customBgUrl={customBgUrl}
            selectedId={selectedId}
            gridSnap={gridSnap}
            onWidgetPointerDown={onPointerDown}
          />
        </div>

        <div style={{ marginTop: '12px' }} class="row">
          <div class="field" style={{ marginBottom: 0 }}>
            <label htmlFor="ed-bg-preset">Background Preset</label>
            <select
              id="ed-bg-preset"
              value={draft.bg}
              onChange={(e) =>
                pushDraft({ ...draft, bg: (e.target as HTMLSelectElement).value as BgPreset })
              }
            >
              <option value="slate">Slate (Built-in)</option>
              <option value="obsidian_gold">Obsidian Gold (Built-in)</option>
              <option value="none">Solid Color</option>
              {sdBgs.length > 0 && (
                <optgroup label="SD Card Backgrounds">
                  {sdBgs.map((b) => (
                    <option key={b.name} value={`sd:${b.name}`}>
                      SD: {b.name}
                    </option>
                  ))}
                </optgroup>
              )}
              {draft.bg.startsWith('sd:') && !sdBgs.some((b) => `sd:${b.name}` === draft.bg) && (
                <option value={draft.bg}>SD: {draft.bg.slice(3)} (missing)</option>
              )}
            </select>
          </div>
          <div class="field" style={{ marginBottom: 0 }}>
            <label htmlFor="ed-bg-color">Solid Background Color</label>
            <input
              id="ed-bg-color"
              type="color"
              value={draft.bg_color}
              onInput={(e) => pushDraft({ ...draft, bg_color: (e.target as HTMLInputElement).value })}
            />
          </div>
          {draft.bg.startsWith('sd:') && (
            <button
              type="button"
              class="btn danger"
              disabled={bgBusy || !sdOk}
              onClick={handleDeleteBg}
              style={{ alignSelf: 'flex-end' }}
            >
              Delete Selected
            </button>
          )}
        </div>

        <div
          style={{
            marginTop: '12px',
            paddingTop: '12px',
            borderTop: '1px solid var(--border)',
          }}
        >
          <div class="row" style={{ justifyContent: 'space-between', marginBottom: '8px' }}>
            <span style={{ fontSize: '12px', fontWeight: 700, color: 'var(--text)' }}>
              Custom SD Background ({sdBgs.length}/10)
            </span>
            {bgMsg && <span class="pill" style={{ fontSize: '11px' }}>{bgMsg}</span>}
          </div>
          {!sdOk ? (
            <div style={{ fontSize: '12px', color: 'var(--muted)' }}>
              Insert a FAT32 microSD card into the ESP32 to upload custom backgrounds.
            </div>
          ) : (
            <div class="row" style={{ alignItems: 'flex-end' }}>
              <div class="field" style={{ marginBottom: 0, flex: '1 1 160px' }}>
                <label htmlFor="ed-sd-file">Image File (PNG/JPG/WebP/BMP/GIF)</label>
                <input
                  id="ed-sd-file"
                  ref={bgFileInputRef}
                  type="file"
                  accept="image/*"
                  disabled={bgBusy}
                  onChange={(e) => {
                    const f = (e.target as HTMLInputElement).files?.[0] ?? null;
                    setBgFile(f);
                    if (f && !bgName.trim()) {
                      setBgName(
                        f.name
                          .replace(/\.[^.]+$/, '')
                          .toLowerCase()
                          .replace(/[^a-z0-9_-]+/g, '_')
                          .replace(/^[_-]+|[_-]+$/g, '')
                          .slice(0, 24)
                      );
                    }
                  }}
                />
              </div>
              <div class="field" style={{ marginBottom: 0, width: '130px' }}>
                <label htmlFor="ed-sd-name">Name</label>
                <input
                  id="ed-sd-name"
                  type="text"
                  maxLength={24}
                  placeholder="my_bg"
                  disabled={bgBusy}
                  value={bgName}
                  onInput={(e) => setBgName((e.target as HTMLInputElement).value)}
                />
              </div>
              <div class="field" style={{ marginBottom: 0, width: '125px' }}>
                <label htmlFor="ed-sd-fit">Fit</label>
                <select
                  id="ed-sd-fit"
                  disabled={bgBusy}
                  value={bgFit}
                  onChange={(e) =>
                    setBgFit((e.target as HTMLSelectElement).value === 'contain' ? 'contain' : 'cover')
                  }
                >
                  <option value="cover">Cover (Crop)</option>
                  <option value="contain">Contain (Fit)</option>
                </select>
              </div>
              <button
                type="button"
                class="btn primary"
                disabled={bgBusy || !bgFile}
                onClick={handleUploadBg}
              >
                {bgBusy ? 'Uploading...' : 'Upload to SD'}
              </button>
            </div>
          )}
        </div>
      </div>

      <div class="card">
        <div class="card-title">
          <h2 class="section-heading">{selected ? `Inspector: ${WIDGET_LABELS[selected.type]}` : 'Inspector'}</h2>
          {selected && (
            <button type="button" class="btn danger" onClick={deleteSelected}>
              Delete
            </button>
          )}
        </div>

        {!selected ? (
          <div style={{ color: 'var(--muted)', fontSize: '13px' }}>
            Click a widget on the canvas to move, resize, or edit its binding.
          </div>
        ) : (
          <div>
            <div class="field-2col">
              <div class="field">
                <label htmlFor="ed-x">X</label>
                <IntInput
                  id="ed-x"
                  value={selected.x}
                  min={0}
                  max={320}
                  resetKey={selected.id}
                  onCommit={(n) => updateWidget(selected.id, { x: n })}
                />
              </div>
              <div class="field">
                <label htmlFor="ed-y">Y</label>
                <IntInput
                  id="ed-y"
                  value={selected.y}
                  min={0}
                  max={226}
                  resetKey={selected.id}
                  onCommit={(n) => updateWidget(selected.id, { y: n })}
                />
              </div>
              <div class="field">
                <label htmlFor="ed-w">Width</label>
                <IntInput
                  id="ed-w"
                  value={selected.w}
                  min={8}
                  max={320}
                  resetKey={selected.id}
                  onCommit={(n) => updateWidget(selected.id, { w: n })}
                />
              </div>
              <div class="field">
                <label htmlFor="ed-h">Height</label>
                <IntInput
                  id="ed-h"
                  value={selected.h}
                  min={8}
                  max={226}
                  resetKey={selected.id}
                  onCommit={(n) => updateWidget(selected.id, { h: n })}
                />
              </div>
            </div>

            {selected.type !== 'clock' && selected.type !== 'panel' && (
              <div class="field">
                <label htmlFor="ed-sensor">Sensor Binding</label>
                <SensorPicker
                  id="ed-sensor"
                  value={selected.sensor}
                  allowStatic={selected.type === 'label'}
                  tree={sensorTree}
                  liveValues={liveValues}
                  s1Data={s1Data}
                  slotMappings={slotMappings}
                  onChange={(nextSensor, unit) => {
                    if (selected.type === 'label' && nextSensor) {
                      const prevSensor = selected.sensor;
                      const prevFmt = selected.fmt ?? '{}';
                      const shouldSuggest =
                        !prevSensor ||
                        prevFmt === '{}' ||
                        prevFmt === suggestFormatForSensor(prevSensor);
                      updateWidget(selected.id, {
                        sensor: nextSensor,
                        ...(shouldSuggest ? { fmt: suggestFormatForSensor(nextSensor) } : {}),
                      });
                    } else if (
                      (selected.type === 'arc' ||
                        selected.type === 'bar' ||
                        selected.type === 'sparkline') &&
                      nextSensor
                    ) {
                      const curMin = selected.min ?? 0;
                      const curMax = selected.max ?? 100;
                      const prevSuggested = selected.sensor
                        ? suggestRangeForSensor(selected.sensor)
                        : null;
                      const isDefaultRange = curMin === 0 && curMax === 100;
                      const matchesPrevSuggested =
                        prevSuggested !== null &&
                        curMin === prevSuggested.min &&
                        curMax === prevSuggested.max;
                      const nextRange = suggestRangeForSensor(nextSensor, unit);
                      updateWidget(selected.id, {
                        sensor: nextSensor,
                        ...(nextRange && (isDefaultRange || matchesPrevSuggested) ? nextRange : {}),
                      });
                    } else {
                      updateWidget(selected.id, { sensor: nextSensor });
                    }
                  }}
                />
              </div>
            )}

            {selected.type === 'label' && !selected.sensor && (
              <div class="field">
                <label htmlFor="ed-static-text">Static Text</label>
                <input
                  id="ed-static-text"
                  type="text"
                  value={selected.text ?? ''}
                  onInput={(e) => updateWidget(selected.id, { text: (e.target as HTMLInputElement).value })}
                />
              </div>
            )}

            {selected.type === 'label' && selected.sensor && (() => {
              const rawFmt = selected.fmt ?? '{}';
              const parsed = parseFmt(rawFmt);
              const rawOpen = showRawFmt || !parsed.isStandard;
              const liveVal = Object.hasOwn(s1Data, selected.sensor)
                ? s1Data[selected.sensor]
                : undefined;
              return (
                <div class="field" style={{ marginBottom: '12px' }}>
                  <div class="row" style={{ justifyContent: 'space-between', marginBottom: '2px' }}>
                    <label style={{ margin: 0 }}>Display Format</label>
                    <span class="pill mono" style={{ padding: '2px 8px', fontSize: '11px' }}>
                      Preview: {previewFmt(rawFmt, liveVal)}
                    </span>
                  </div>
                  <div class="field-2col">
                    <div class="field" style={{ marginBottom: '6px' }}>
                      <label htmlFor="ed-fmt-prefix">Prefix</label>
                      <input
                        id="ed-fmt-prefix"
                        type="text"
                        placeholder="e.g. Ram: "
                        value={parsed.isStandard ? parsed.prefix : ''}
                        onInput={(e) => {
                          const prefix = (e.target as HTMLInputElement).value;
                          updateWidget(selected.id, {
                            fmt: buildFmt(prefix, parsed.decimals, parsed.suffix),
                          });
                        }}
                      />
                    </div>
                    <div class="field" style={{ marginBottom: '6px' }}>
                      <label htmlFor="ed-fmt-suffix">Suffix / Unit</label>
                      <input
                        id="ed-fmt-suffix"
                        type="text"
                        placeholder="e.g. °C"
                        value={parsed.isStandard ? parsed.suffix : ''}
                        onInput={(e) => {
                          const suffix = (e.target as HTMLInputElement).value;
                          updateWidget(selected.id, {
                            fmt: buildFmt(parsed.isStandard ? parsed.prefix : '', parsed.decimals, suffix),
                          });
                        }}
                      />
                    </div>
                  </div>
                  <div class="field" style={{ marginBottom: '6px' }}>
                    <label htmlFor="ed-fmt-dec">Decimals</label>
                    <select
                      id="ed-fmt-dec"
                      value={parsed.decimals}
                      onChange={(e) => {
                        const dec = Number((e.target as HTMLSelectElement).value) === 1 ? 1 : 0;
                        updateWidget(selected.id, {
                          fmt: buildFmt(parsed.isStandard ? parsed.prefix : '', dec, parsed.suffix),
                        });
                      }}
                    >
                      <option value={0}>Whole number (42)</option>
                      <option value={1}>1 decimal (42.5)</option>
                    </select>
                  </div>
                  <div class="chip-row">
                    {UNIT_CHIPS.map((unit) => {
                      const active = parsed.isStandard && parsed.suffix === unit;
                      return (
                        <button
                          key={unit}
                          type="button"
                          class={`chip ${active ? 'active' : ''}`}
                          onClick={() =>
                            updateWidget(selected.id, {
                              fmt: buildFmt(
                                parsed.isStandard ? parsed.prefix : '',
                                parsed.decimals,
                                active ? '' : unit
                              ),
                            })
                          }
                        >
                          {unit.trim() || unit}
                        </button>
                      );
                    })}
                  </div>
                  <div class="row" style={{ justifyContent: 'space-between' }}>
                    <button
                      type="button"
                      class="link-btn"
                      onClick={() => setShowRawFmt((prev) => !prev)}
                    >
                      {rawOpen ? 'Hide advanced template' : 'Advanced template'}
                    </button>
                  </div>
                  {rawOpen && (
                    <input
                      type="text"
                      class="mono"
                      style={{ marginTop: '4px', fontSize: '12px' }}
                      value={rawFmt}
                      onInput={(e) =>
                        updateWidget(selected.id, { fmt: (e.target as HTMLInputElement).value })
                      }
                    />
                  )}
                </div>
              );
            })()}

            {(selected.type === 'label' || selected.type === 'clock') && (() => {
              const curSize = selected.font ?? (selected.type === 'clock' ? 36 : 14);
              const isCustom = customSizeMode || !FONT_SIZES.includes(curSize);
              const curatedFonts = fonts.filter((f) => f.curated);
              const otherFonts = fonts.filter((f) => !f.curated);
              return (
                <>
                  <div class="field">
                    <label htmlFor="ed-font-family">Font Family</label>
                    <select
                      id="ed-font-family"
                      value={selected.font_family ?? 'montserrat'}
                      onChange={(e) => {
                        const v = (e.target as HTMLSelectElement).value;
                        updateWidget(selected.id, {
                          font_family: v === 'montserrat' ? undefined : v,
                        });
                      }}
                    >
                      <option value="montserrat">Built-in (Montserrat)</option>
                      {curatedFonts.length > 0 && (
                        <optgroup label="Popular Windows Fonts">
                          {curatedFonts.map((f) => (
                            <option key={f.id} value={f.id}>{f.name}</option>
                          ))}
                        </optgroup>
                      )}
                      {otherFonts.length > 0 && (
                        <optgroup label="All Installed Fonts">
                          {otherFonts.map((f) => (
                            <option key={f.id} value={f.id}>{f.name}</option>
                          ))}
                        </optgroup>
                      )}
                    </select>
                  </div>
                  <div class="field-2col">
                    <div class="field">
                      <label htmlFor="ed-font-size">Font Size</label>
                      <select
                        id="ed-font-size"
                        value={isCustom ? 'custom' : String(curSize)}
                        onChange={(e) => {
                          const v = (e.target as HTMLSelectElement).value;
                          if (v === 'custom') {
                            setCustomSizeMode(true);
                          } else {
                            setCustomSizeMode(false);
                            updateWidget(selected.id, { font: Number(v) });
                          }
                        }}
                      >
                        {FONT_SIZES.map((sz) => (
                          <option key={sz} value={String(sz)}>{sz} px</option>
                        ))}
                        <option value="custom">Custom...</option>
                      </select>
                      {isCustom && (
                        <IntInput
                          id="ed-font-size-custom"
                          min={8}
                          max={64}
                          value={curSize}
                          placeholder="8-64"
                          resetKey={selected.id}
                          onCommit={(n) => updateWidget(selected.id, { font: clamp(n, 8, 64) })}
                        />
                      )}
                    </div>
                    <div class="field">
                      <label htmlFor="ed-align">Align &amp; Style</label>
                      <div class="row" style={{ gap: '6px', flexWrap: 'nowrap' }}>
                        <select
                          id="ed-align"
                          style={{ flex: '1 1 auto' }}
                          value={selected.align ?? 'left'}
                          onChange={(e) =>
                            updateWidget(selected.id, { align: (e.target as HTMLSelectElement).value as TextAlign })
                          }
                        >
                          <option value="left">Left</option>
                          <option value="center">Center</option>
                          <option value="right">Right</option>
                        </select>
                        <button
                          type="button"
                          title="Bold"
                          class={`btn ${selected.bold ? 'primary' : ''}`}
                          style={{ padding: '6px 9px', fontWeight: 800 }}
                          onClick={() =>
                            updateWidget(selected.id, { bold: !selected.bold })
                          }
                        >
                          B
                        </button>
                        <button
                          type="button"
                          title="Italic"
                          class={`btn ${selected.italic ? 'primary' : ''}`}
                          style={{ padding: '6px 10px', fontStyle: 'italic' }}
                          onClick={() =>
                            updateWidget(selected.id, { italic: !selected.italic })
                          }
                        >
                          I
                        </button>
                      </div>
                    </div>
                  </div>
                </>
              );
            })()}

            <div class="field-2col">
              <div class="field">
                <label htmlFor="ed-color">Primary Color</label>
                <input
                  id="ed-color"
                  type="color"
                  value={selected.color ?? '#FFFFFF'}
                  onInput={(e) => updateWidget(selected.id, { color: (e.target as HTMLInputElement).value })}
                />
              </div>
              {(selected.type === 'arc' || selected.type === 'bar' || selected.type === 'panel') && (
                <div class="field">
                  <label htmlFor="ed-track">Track / Border</label>
                  <input
                    id="ed-track"
                    type="color"
                    value={selected.track ?? '#515151'}
                    onInput={(e) => updateWidget(selected.id, { track: (e.target as HTMLInputElement).value })}
                  />
                </div>
              )}
            </div>

            {(selected.type === 'arc' || selected.type === 'bar' || selected.type === 'sparkline') && (
              <>
                <div class="field-2col">
                  <div class="field">
                    <label htmlFor="ed-min">Min</label>
                    <IntInput
                      id="ed-min"
                      value={selected.min ?? 0}
                      resetKey={selected.id}
                      onCommit={(n) => updateWidget(selected.id, { min: n })}
                    />
                  </div>
                  <div class="field">
                    <label htmlFor="ed-max">Max</label>
                    <IntInput
                      id="ed-max"
                      value={selected.max ?? 100}
                      resetKey={selected.id}
                      onCommit={(n) => updateWidget(selected.id, { max: n })}
                    />
                  </div>
                </div>
                {isRangeInvalid(selected) && (
                  <div role="alert" style={{ color: 'var(--err)', fontSize: '12px', marginTop: '-4px', marginBottom: '8px' }}>
                    Min must be less than Max.
                  </div>
                )}
              </>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
