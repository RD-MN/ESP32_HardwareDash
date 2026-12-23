export interface ParsedFormat {
  prefix: string;
  decimals: 0 | 1;
  suffix: string;
  isStandard: boolean;
}

export const UNIT_CHIPS = ['%', '°C', ' W', ' RPM', ' MHz', ' mb', ' GB', ' FPS'] as const;

export function parseFmt(fmt: string): ParsedFormat {
  const idx1 = fmt.indexOf('{:.1}');
  if (idx1 !== -1) {
    const rest = fmt.slice(idx1 + 5);
    if (!rest.includes('{:.1}') && !rest.includes('{}')) {
      return {
        prefix: fmt.slice(0, idx1),
        decimals: 1,
        suffix: rest,
        isStandard: true,
      };
    }
  }
  const idx0 = fmt.indexOf('{}');
  if (idx0 !== -1) {
    const rest = fmt.slice(idx0 + 2);
    if (!rest.includes('{}') && !rest.includes('{:.1}')) {
      return {
        prefix: fmt.slice(0, idx0),
        decimals: 0,
        suffix: rest,
        isStandard: true,
      };
    }
  }
  return {
    prefix: fmt,
    decimals: 0,
    suffix: '',
    isStandard: false,
  };
}

export function buildFmt(prefix: string, decimals: 0 | 1, suffix: string): string {
  return `${prefix}${decimals === 1 ? '{:.1}' : '{}'}${suffix}`;
}

export function suggestFormatForSensor(sensorKey: string): string {
  const k = sensorKey.toLowerCase();
  if (/^slot[1-6]$/.test(k)) return '{}';
  if (k === 'ram_used') return 'Ram: {} mb';
  if (k === 'vram_used') return 'VRam: {} mb';
  if (k === 'fps') return '{} FPS';
  if (k.includes('temp')) return '{:.1}°C';
  if (k.includes('percent') || k.includes('load')) return '{}%';
  if (k.includes('watt') || k.includes('power')) return '{} W';
  if (k.includes('rpm') || k.includes('fan')) return '{} RPM';
  if (k.includes('clock') || k.includes('mhz')) return '{} MHz';
  return '{}';
}

export function previewFmt(fmt: string, liveVal: string | number | undefined): string {
  const sample: string | number = liveVal === undefined ? 42.5 : liveVal;
  if (typeof sample === 'string') {
    if (fmt.includes('{:.1}')) return fmt.replace('{:.1}', sample);
    if (fmt.includes('{}')) return fmt.replace('{}', sample);
    return sample;
  }
  if (fmt.includes('{:.1}')) return fmt.replace('{:.1}', sample.toFixed(1));
  if (fmt.includes('{}')) return fmt.replace('{}', Math.round(sample).toString());
  return fmt;
}
