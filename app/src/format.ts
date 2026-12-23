import type { CollectionId, Job, LibraryFilter, Network } from "./types";

export function ipv4(net: Network): string {
  const found = net.addrs.find(
    (a) => a.ip.includes(".") && !a.ip.startsWith("169.254.") && a.ip !== "0.0.0.0",
  );
  return found?.ip ?? "no IPv4";
}

export function linkName(net: Network): string {
  if (net.name.startsWith("feth") || net.kind === "usb") return "USB Tether";
  if (net.kind === "wifi") return "Wi-Fi";
  if (net.kind === "ethernet") return "Ethernet";
  if (net.kind === "vpn") return "VPN";
  if (net.kind === "bridge") return "Bridge";
  return net.display_name || net.name;
}

export function netTone(net: Network): "wifi" | "ethernet" | "usb" | "extra" {
  if (net.kind === "wifi") return "wifi";
  if (net.kind === "ethernet") return "ethernet";
  if (net.kind === "usb" || net.name.startsWith("feth")) return "usb";
  return "extra";
}

export function formatBytes(n: number): string {
  if (!n) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = n;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i += 1;
  }
  const digits = i === 0 || value >= 100 ? 0 : value >= 10 ? 1 : 2;
  return `${value.toFixed(digits)} ${units[i]}`;
}

export function formatOffset(n: number): string {
  const value = Math.max(0, n);
  if (value < 1024) return `${Math.round(value)} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  if (value < 10 * 1024 * 1024 * 1024) return `${(value / (1024 * 1024)).toFixed(2)} MB`;
  return `${(value / (1024 * 1024 * 1024)).toFixed(3)} GB`;
}

export function formatSpeed(bps: number): string {
  if (!bps || bps < 1) return "0.0 MB/s";
  if (bps < 1024 * 1024) return `${(bps / 1024).toFixed(1)} KB/s`;
  return `${(bps / (1024 * 1024)).toFixed(1)} MB/s`;
}

export function speedParts(bps: number): { value: string; unit: string } {
  if (!bps || bps < 1) return { value: "0.0", unit: "MB/s" };
  if (bps < 1024 * 1024) return { value: (bps / 1024).toFixed(1), unit: "KB/s" };
  return { value: (bps / (1024 * 1024)).toFixed(1), unit: "MB/s" };
}

export function percent(job: Job): number {
  if (!job.total || job.total <= 0) return 0;
  return Math.min(100, (job.downloaded / job.total) * 100);
}

export function etaShort(job: Job): string {
  if (job.state === "completed") return "Done";
  if (job.state === "paused") return "Paused";
  if (job.state === "queued") return "Queued";
  if (job.state === "failed") return "Failed";
  if (job.state === "cancelled") return "Cancelled";
  if (!job.total || job.bps <= 1) return "—";
  const seconds = Math.max(0, (job.total - job.downloaded) / job.bps);
  if (seconds < 60) return `${Math.round(seconds)}s`;
  if (seconds < 3600) {
    const m = Math.floor(seconds / 60);
    const s = Math.round(seconds % 60);
    return `${m}m ${s.toString().padStart(2, "0")}s`;
  }
  return `${(seconds / 3600).toFixed(1)}h`;
}

export function jobActiveTone(job: Job, networks: Network[]): "wifi" | "ethernet" | "usb" | "extra" {
  const lead = job.iface.slice().sort((a, b) => b.bps - a.bps)[0];
  if (lead) {
    const hit = networks.find((n) => n.id === lead.id || n.display_name === lead.name || linkName(n) === lead.name);
    if (hit) return netTone(hit);
  }
  if (job.interfaces.length === 1) {
    const hit = networks.find((n) => n.name === job.interfaces[0]);
    if (hit) return netTone(hit);
  }
  return "extra";
}

export function etaLong(job: Job): string {
  const short = etaShort(job);
  if (["Paused", "Waiting", "Retry ready", "Cancelled", "Done", "—"].includes(short)) return short;
  return short;
}

export function jobTitle(job: Job): string {
  if (job.filename) return job.filename;
  if (job.url.startsWith("magnet:")) return "Magnet link";
  if (job.url.includes("/") && !job.url.includes("://")) {
    const name = job.url.split("/").filter(Boolean).pop();
    if (name) return name;
  }
  try {
    const name = new URL(job.url).pathname.split("/").filter(Boolean).pop();
    if (name) return name;
  } catch {
    /* keep the raw URL */
  }
  return job.url;
}

export function jobPlace(job: Job): string {
  if (job.path) return job.path;
  if (job.filename) return `${job.dest_dir.replace(/\/$/, "")}/${job.filename}`;
  return job.dest_dir;
}

export function jobNetworks(job: Job, networks: Network[] = []): string {
  if (job.interfaces.length === 0) return "Available networks on resume";
  return job.interfaces
    .map((name) => {
      const net = networks.find((item) => item.name === name);
      return net ? `${linkName(net)} (${name})` : name;
    })
    .join(", ");
}

export function hostOf(url: string): string {
  if (url.startsWith("magnet:")) return "BitTorrent";
  if (url.endsWith(".torrent") || url.includes(".torrent")) return "Torrent file";
  try {
    return new URL(url).host || url;
  } catch {
    return url.split("/").filter(Boolean).pop() ?? url;
  }
}

export function isRunning(job: Job): boolean {
  return ["queued", "starting", "downloading", "finishing"].includes(job.state);
}

export function isActive(job: Job): boolean {
  return ["starting", "downloading", "finishing"].includes(job.state);
}

export function stateLabel(job: Job): string {
  switch (job.state) {
    case "queued":
      return "Queued";
    case "starting":
      return job.downloaded > 0 ? "Downloading" : "Starting";
    case "downloading":
      return "Downloading";
    case "finishing":
      return "Finishing";
    case "paused":
      return "Paused";
    case "cancelled":
      return "Cancelled";
    case "completed":
      return "Completed";
    case "failed":
      return "Failed";
    default:
      return job.state;
  }
}

export function matchesLibrary(job: Job, filter: LibraryFilter): boolean {
  if (filter === "all") return true;
  if (filter === "active") return isActive(job) || job.state === "queued";
  if (filter === "queued") return job.state === "queued";
  if (filter === "paused") return job.state === "paused" || job.state === "cancelled";
  if (filter === "completed") return job.state === "completed";
  return job.state === "failed";
}

const COLLECTION_EXT: Record<CollectionId, string[]> = {
  documents: ["pdf", "doc", "docx", "txt", "md", "rtf", "odt", "csv", "xls", "xlsx", "ppt", "pptx"],
  video: ["mp4", "mkv", "mov", "webm", "avi", "m4v"],
  audio: ["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus"],
  archives: ["zip", "tar", "gz", "tgz", "xz", "7z", "rar", "zst", "bz2"],
  software: ["dmg", "pkg", "exe", "msi", "iso", "img", "deb", "rpm", "appimage", "apk"],
};

export function extensionOf(job: Job): string {
  const name = jobTitle(job);
  const parts = name.split(".");
  if (parts.length < 2) return "";
  return parts[parts.length - 1].toLowerCase();
}

export function inCollection(job: Job, collection: CollectionId): boolean {
  const ext = extensionOf(job);
  if (collection === "archives" && jobTitle(job).includes(".tar.")) return true;
  return COLLECTION_EXT[collection].includes(ext);
}

export function isMedia(job: Job): boolean {
  return inCollection(job, "video") || inCollection(job, "audio");
}

export function todayLabel(): string {
  return new Date().toLocaleDateString("en-US", {
    month: "short",
    day: "2-digit",
    year: "numeric",
  });
}

export function timeLabel(unix: number): string {
  if (!unix) return "—";
  return new Date(unix * 1000).toLocaleTimeString("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

export function shortId(id: string): string {
  return id.slice(0, 8);
}

export function activeChunks(job: Job): number {
  if (job.kind === "torrent" && (job.pieces_active ?? 0) > 0) return job.pieces_active ?? 0;
  return (job.segments ?? []).filter(([start, pos, end]) => pos > start && pos < end).length;
}

export function verifiedChunks(job: Job): number {
  if (job.kind === "torrent" && (job.pieces_total ?? 0) > 0) return job.pieces_have ?? 0;
  return (job.segments ?? []).filter(([start, pos, end]) => pos >= end && end > start).length;
}

export function chunkTotal(job: Job): number | string {
  if (job.kind === "torrent" && (job.pieces_total ?? 0) > 0) return job.pieces_total ?? 0;
  return (job.segments ?? []).length || "—";
}

export function guessName(source: string): string {
  if (!source.trim()) return "";
  if (source.startsWith("magnet:")) return "Magnet link";
  try {
    const name = new URL(source).pathname.split("/").filter(Boolean).pop();
    if (name) return decodeURIComponent(name);
  } catch {
    const name = source.split("/").filter(Boolean).pop();
    if (name) return name;
  }
  return "";
}

export function protocolOf(source: string): string {
  if (source.startsWith("magnet:") || source.endsWith(".torrent")) return "BitTorrent";
  if (source.startsWith("https://")) return "HTTPS";
  if (source.startsWith("http://")) return "HTTP";
  return "—";
}
