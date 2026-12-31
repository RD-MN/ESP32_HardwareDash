import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { HardwareNode, SlotMapping } from '../types';

interface Props {
  id?: string;
  value: string | undefined;
  allowStatic: boolean;
  tree: HardwareNode[];
  liveValues: Record<string, number>;
  s1Data: Record<string, string | number>;
  slotMappings: Record<string, SlotMapping>;
  onChange: (sensorKey: string | undefined, unit?: string) => void;
}

interface PickerOption {
  key: string;
  label: string;
  sub: string;
  unit: string;
  fallbackVal?: number;
  isSlot?: boolean;
}

interface PickerGroup {
  id: string;
  title: string;
  searchHint: string;
  options: PickerOption[];
}

const VIRTUAL_ADAPTER_TOKENS = [
  'virtual',
  'vpn',
  'loopback',
  'pseudo',
  'vmware',
  'isatap',
  'bluetooth',
  'wsl',
  'veth',
  'hyper-v',
  'npcap',
  'pcap',
  'wan',
  'filter',
  'qos packet scheduler',
  'lightweight',
  'wfp ',
  'kernel',
  'depurador',
  '*',
  'tun',
  'tap',
] as const;

function isVirtualNetworkAdapter(name: string): boolean {
  const low = name.trim().toLowerCase();
  return !low || VIRTUAL_ADAPTER_TOKENS.some((tok) => low.includes(tok));
}

function hwSearchKeywords(hwType: string): string {
  if (hwType === 'Cpu') return 'cpu processor';
  if (hwType.startsWith('Gpu')) return 'gpu graphics video vram';
  if (hwType === 'Memory') return 'ram memory mem';
  if (hwType === 'Network') return 'network net wifi wi-fi ethernet internet lan';
  if (hwType === 'Storage') return 'disk drive ssd nvme hdd storage';
  if (hwType === 'Motherboard') return 'motherboard mobo board fan fans';
  if (hwType === 'Controller') return 'controller fan pump aio';
  return hwType.toLowerCase();
}

const QUICK_ALIASES: { key: string; label: string; unit: string }[] = [
  { key: 'cpu_percent', label: 'CPU Usage', unit: '%' },
  { key: 'cpu_temp', label: 'CPU Temp', unit: '°C' },
  { key: 'cpu_watt', label: 'CPU Power', unit: 'W' },
  { key: 'cpu_rpm', label: 'CPU Fan', unit: 'RPM' },
  { key: 'gpu_percent', label: 'GPU Usage', unit: '%' },
  { key: 'gpu_temp', label: 'GPU Temp', unit: '°C' },
  { key: 'gpu_watt', label: 'GPU Power', unit: 'W' },
  { key: 'gpu_clock', label: 'GPU Clock', unit: 'MHz' },
  { key: 'gpu_rpm', label: 'GPU Fan', unit: 'RPM' },
  { key: 'vram_used', label: 'VRAM Used', unit: 'MB' },
  { key: 'fps', label: 'FPS', unit: 'FPS' },
  { key: 'ram_used', label: 'RAM Used', unit: 'MB' },
  { key: 'case_rpm', label: 'Case Fan', unit: 'RPM' },
];

const SLOT_KEYS = ['slot1', 'slot2', 'slot3', 'slot4', 'slot5', 'slot6'] as const;

function hwGroupRank(node: HardwareNode): number {
  if (node.hw_type === 'Cpu') return 0;
  if (node.hw_type.startsWith('Gpu')) return 1;
  if (node.hw_type === 'Memory') return 2;
  if (node.hw_type === 'Network') return isVirtualNetworkAdapter(node.hw) ? 7 : 3;
  if (node.hw_type === 'Storage') return 4;
  if (node.hw_type === 'Motherboard') return 5;
  return 6;
}

function hwGroupLabel(node: HardwareNode): string {
  if (node.hw_type === 'Cpu') return `CPU: ${node.hw}`;
  if (node.hw_type.startsWith('Gpu')) return `GPU: ${node.hw}`;
  if (node.hw_type === 'Memory') return `RAM / Memory: ${node.hw}`;
  if (node.hw_type === 'Network') {
    return isVirtualNetworkAdapter(node.hw)
      ? `Virtual / Filter Network: ${node.hw}`
      : `Network: ${node.hw}`;
  }
  if (node.hw_type === 'Storage') return `Disk: ${node.hw}`;
  if (node.hw_type === 'Motherboard') return `Motherboard & Fans: ${node.hw}`;
  return `${node.hw_type}: ${node.hw}`;
}

function sensorTypeRank(sensorType: string): number {
  switch (sensorType) {
    case 'Load':
      return 0;
    case 'Temperature':
      return 1;
    case 'Power':
      return 2;
    case 'Fan':
      return 3;
    case 'Clock':
      return 4;
    case 'SmallData':
    case 'Data':
      return 5;
    case 'Throughput':
      return 6;
    case 'Voltage':
      return 7;
    default:
      return 8;
  }
}

function formatPreviewNumber(val: number, unit: string): string {
  if (!Number.isFinite(val)) return '--';
  const rounded =
    Math.abs(val) >= 100 || unit === 'RPM' || unit === 'MHz' || unit === 'FPS' || unit === 'MB'
      ? Math.round(val).toString()
      : val.toFixed(1).replace(/\.0$/, '');
  if (!unit) return rounded;
  return unit === '%' || unit === '°C' ? `${rounded}${unit}` : `${rounded} ${unit}`;
}

function formatOptionValue(
  opt: PickerOption,
  liveValues: Record<string, number>,
  s1Data: Record<string, string | number>
): string {
  if (opt.isSlot && Object.hasOwn(s1Data, opt.key)) {
    return String(s1Data[opt.key]);
  }
  if (Object.hasOwn(liveValues, opt.key)) {
    return formatPreviewNumber(liveValues[opt.key], opt.unit);
  }
  if (opt.fallbackVal !== undefined) {
    return formatPreviewNumber(opt.fallbackVal, opt.unit);
  }
  if (Object.hasOwn(s1Data, opt.key)) {
    const raw = s1Data[opt.key];
    return typeof raw === 'number' ? formatPreviewNumber(raw, opt.unit) : String(raw);
  }
  return '--';
}

export function SensorPicker({
  id,
  value,
  allowStatic,
  tree,
  liveValues,
  s1Data,
  slotMappings,
  onChange,
}: Props) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDocDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    window.addEventListener('mousedown', onDocDown);
    window.addEventListener('keydown', onKey);
    window.setTimeout(() => searchRef.current?.focus(), 0);
    return () => {
      window.removeEventListener('mousedown', onDocDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const groups = useMemo<PickerGroup[]>(() => {
    const quickOpts: PickerOption[] = [
      ...QUICK_ALIASES.map((a) => ({
        key: a.key,
        label: a.label,
        sub: a.key,
        unit: a.unit,
      })),
      ...SLOT_KEYS.map((sk, idx) => {
        const mapping = Object.hasOwn(slotMappings, sk) ? slotMappings[sk] : undefined;
        const src = mapping?.source ? ` (${mapping.source})` : '';
        return {
          key: sk,
          label: `Slot ${idx + 1}${src}`,
          sub: sk,
          unit: '',
          isSlot: true,
        };
      }),
    ];

    const out: PickerGroup[] = [
      { id: 'quick', title: 'Quick / Common', searchHint: 'quick common aliases slots', options: quickOpts },
    ];

    const sortedNodes = [...tree].sort(
      (a, b) => hwGroupRank(a) - hwGroupRank(b) || a.hw.localeCompare(b.hw)
    );
    for (const node of sortedNodes) {
      if (!node.sensors.length) continue;
      const sortedSensors = [...node.sensors].sort(
        (a, b) => sensorTypeRank(a.type) - sensorTypeRank(b.type) || a.name.localeCompare(b.name)
      );
      out.push({
        id: `${node.hw_type}:${node.hw}`,
        title: hwGroupLabel(node),
        searchHint: hwSearchKeywords(node.hw_type),
        options: sortedSensors.map((s) => ({
          key: s.key,
          label: s.name,
          sub: s.key,
          unit: s.unit,
          fallbackVal: s.val,
        })),
      });
    }

    return out;
  }, [tree, slotMappings]);

  const selectedOption = useMemo<PickerOption | null>(() => {
    if (!value) return null;
    for (const g of groups) {
      const hit = g.options.find((o) => o.key === value);
      if (hit) return hit;
    }
    return { key: value, label: value, sub: value, unit: '' };
  }, [groups, value]);

  const q = query.trim().toLowerCase();
  const filteredGroups = useMemo(() => {
    if (!q) return groups;
    return groups
      .map((g) => {
        const groupMatch = g.title.toLowerCase().includes(q) || g.searchHint.includes(q);
        const options = groupMatch
          ? g.options
          : g.options.filter(
              (o) => o.label.toLowerCase().includes(q) || o.sub.toLowerCase().includes(q)
            );
        return { ...g, options };
      })
      .filter((g) => g.options.length > 0);
  }, [groups, q]);

  const showStatic = allowStatic && (!q || 'static text'.includes(q));

  const choose = (key: string | undefined, unit?: string) => {
    onChange(key, unit);
    setOpen(false);
    setQuery('');
  };

  return (
    <div class="sensor-picker" ref={rootRef}>
      <button
        id={id}
        type="button"
        class="sensor-picker-trigger"
        onClick={() => setOpen((prev) => !prev)}
        aria-expanded={open}
      >
        <span class="sensor-picker-trigger-label">
          {selectedOption ? selectedOption.label : '(Static Text)'}
        </span>
        <span class="row" style={{ gap: '8px', flexWrap: 'nowrap', flexShrink: 0 }}>
          {selectedOption && (
            <span class="sensor-picker-val mono">
              {formatOptionValue(selectedOption, liveValues, s1Data)}
            </span>
          )}
          <span style={{ color: 'var(--muted)', fontSize: '10px' }}>{open ? '▲' : '▼'}</span>
        </span>
      </button>

      {open && (
        <div class="sensor-picker-menu">
          <div class="sensor-picker-search">
            <input
              ref={searchRef}
              type="search"
              placeholder="Search CPU, GPU, temp, fan, or key..."
              value={query}
              onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
            />
          </div>
          <div class="sensor-picker-list">
            {showStatic && (
              <button
                type="button"
                class={`sensor-picker-item ${!value ? 'active' : ''}`}
                onClick={() => choose(undefined)}
              >
                <span class="sensor-picker-item-text">
                  <span class="sensor-picker-item-name">(Static Text)</span>
                </span>
              </button>
            )}
            {filteredGroups.map((g) => (
              <div key={g.id} class="sensor-picker-group">
                <div class="sensor-picker-group-title">{g.title}</div>
                {g.options.map((opt) => (
                  <button
                    key={`${g.id}:${opt.key}`}
                    type="button"
                    class={`sensor-picker-item ${value === opt.key ? 'active' : ''}`}
                    onClick={() => choose(opt.key, opt.unit)}
                  >
                    <span class="sensor-picker-item-text">
                      <span class="sensor-picker-item-name">{opt.label}</span>
                      {opt.sub !== opt.label && (
                        <span class="sensor-picker-item-sub mono">{opt.sub}</span>
                      )}
                    </span>
                    <span class="sensor-picker-val mono">
                      {formatOptionValue(opt, liveValues, s1Data)}
                    </span>
                  </button>
                ))}
              </div>
            ))}
            {!showStatic && filteredGroups.length === 0 && (
              <div style={{ padding: '14px 10px', fontSize: '12px', color: 'var(--muted)', textAlign: 'center' }}>
                No matching sensors.
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
