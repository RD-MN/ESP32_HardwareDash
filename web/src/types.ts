export type BgPreset = string;
export type WidgetType = 'label' | 'arc' | 'bar' | 'sparkline' | 'clock' | 'panel';

export interface BgItem {
  name: string;
  has_preview: boolean;
}

export interface BgListResponse {
  sd_ok: boolean;
  items: BgItem[];
}
export type FontSize = 12 | 14 | 16 | 18 | 20 | 22 | 28 | 36;
export type TextAlign = 'left' | 'center' | 'right';

export interface Threshold {
  gt: number;
  color: string;
}

export interface Widget {
  id: string;
  type: WidgetType;
  x: number;
  y: number;
  w: number;
  h: number;
  sensor?: string;
  text?: string;
  fmt?: string;
  font?: FontSize;
  align?: TextAlign;
  color?: string;
  track?: string;
  min?: number;
  max?: number;
  width?: number;
  vertical?: boolean;
  opa?: number;
  border?: number;
  radius?: number;
  thresholds?: Threshold[];
}

export interface Layout {
  ver: number;
  bg: BgPreset;
  bg_color: string;
  widgets: Widget[];
}

export interface SlotMapping {
  source: string;
  format: string;
}

export interface PinnedSensor {
  key: string;
  label: string;
  unit: string;
}

export interface AppConfig {
  poll_ms: number;
  baud_rate: number;
  com_port: string | null;
  nic_mode: string;
  net_unit: string;
  dim_sec: number;
  off_sec: number;
  bri: number;
  dim_bri: number;
  sd_sec: number;
  lan_enabled: boolean;
  lan_pin: string | null;
  lan_pin_set?: boolean;
  port: number;
  run_on_startup: boolean;
  pinned_sensors: PinnedSensor[];
  slot_mappings: Record<string, SlotMapping>;
  layout: Layout;
}

export interface DeviceStatus {
  connected: boolean;
  port: string | null;
  fw: string | null;
  board: string | null;
  active_screen: number;
  sd_ok: boolean;
  sd_mb: number;
  layout_ver: number;
}

export interface PortInfo {
  name: string;
  desc: string;
}

export interface StatusResponse {
  device: DeviceStatus;
  ports: PortInfo[];
  nics: string[];
}

export interface SensorEntry {
  key: string;
  name: string;
  type: string;
  val: number;
  unit: string;
}

export interface HardwareNode {
  hw: string;
  hw_type: string;
  sensors: SensorEntry[];
}

export interface Screen3Data {
  nic: string;
  down: number;
  up: number;
  down_pk: number;
  up_pk: number;
  unit: string;
}

export interface SdFileEntry {
  n: string;
  b: number;
}

export type WsEvent =
  | {
      t: 'telemetry';
      values: Record<string, number>;
      s1: Record<string, string | number>;
      s2: [string, string][];
      s3: Screen3Data;
      scr: number;
    }
  | { t: 'status' } & DeviceStatus
  | { t: 'screen'; id: number };
