export type InterfaceKind =
  | "loopback"
  | "wifi"
  | "ethernet"
  | "usb"
  | "vpn"
  | "bridge"
  | "other";

export interface InterfaceAddr {
  ip: string;
  prefix: number;
}

export interface Network {
  id: string;
  name: string;
  display_name: string;
  kind: InterfaceKind;
  index: number;
  addrs: InterfaceAddr[];
  up: boolean;
  loopback: boolean;
  metered_hint: boolean;
}

export interface IfaceProgress {
  id: string;
  name: string;
  bytes: number;
  bps: number;
  connections: number;
}

export type Segment = [number, number, number];

export interface Job {
  id: string;
  url: string;
  dest_dir: string;
  filename: string | null;
  path: string | null;
  connections: number;
  interfaces: string[];
  allow_metered: boolean;
  sha256: string | null;
  state: string;
  downloaded: number;
  total: number | null;
  bps: number;
  connections_live: number;
  error: string | null;
  file_sha256: string | null;
  iface: IfaceProgress[];
  segments: Segment[];
  pieces_have?: number;
  pieces_total?: number;
  pieces_active?: number;
  kind?: string;
  network_note?: string | null;
  info_hash?: string | null;
  piece_length?: number | null;
  created_at: number;
}

export type LibraryFilter =
  | "all"
  | "active"
  | "queued"
  | "paused"
  | "completed"
  | "failed";

export type CollectionId =
  | "documents"
  | "video"
  | "audio"
  | "archives"
  | "software";

export type UtilityView = "networks" | "torrents" | "media" | "schedule";

export type InspectTab = "overview" | "chunks" | "connections" | "networks" | "logs";

export type NavTarget =
  | { page: "library"; filter: LibraryFilter; collection?: CollectionId }
  | { page: "utility"; view: UtilityView }
  | { page: "settings" };

export interface Prefs {
  dest: string;
  connections: number;
  allowMetered: boolean;
  monochromeMap: boolean;
}

export type HourMode = 0 | 1 | 2; // full, throttled, paused

export interface ScheduleRule {
  id: string;
  title: string;
  detail: string;
  enabled: boolean;
}

export interface ScheduleState {
  master: boolean;
  matrix: HourMode[][];
  rules: ScheduleRule[];
}
