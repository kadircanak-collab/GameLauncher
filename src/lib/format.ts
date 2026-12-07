import { convertFileSrc } from "@tauri-apps/api/core";

export function formatBytes(bytes: number | null | undefined): string {
  if (!bytes || bytes <= 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex++;
  }
  return `${value.toFixed(unitIndex >= 3 ? 2 : 1)} ${units[unitIndex]}`;
}

export function formatPlaytime(seconds: number | null | undefined): string {
  if (!seconds || seconds <= 0) return "Hiç oynanmadı";
  const mins = Math.floor(seconds / 60);
  if (mins < 60) {
    return `${mins} dk`;
  }
  const hours = seconds / 3600;
  if (hours < 10) {
    return `${hours.toFixed(1)} saat`;
  }
  return `${Math.round(hours)} saat`;
}

export function formatHltbHours(hours: number | null | undefined): string {
  if (!hours || hours <= 0) return "—";
  return `${Number.isInteger(hours) ? hours : hours.toFixed(1)} sa`;
}

export function formatRelativeDate(iso: string | null | undefined): string {
  if (!iso) return "—";
  try {
    const date = new Date(iso);
    return new Intl.DateTimeFormat("tr-TR", {
      day: "2-digit",
      month: "short",
      year: "numeric",
    }).format(date);
  } catch {
    return iso;
  }
}

export function resolveImageSrc(
  localPath: string | null | undefined,
  remoteUrl: string | null | undefined
): string | null {
  if (localPath && localPath.trim().length > 0) {
    try {
      return convertFileSrc(localPath);
    } catch {
      // Fallback to remote URL when running outside Tauri webview
    }
  }
  if (remoteUrl && remoteUrl.trim().length > 0) {
    return remoteUrl;
  }
  return null;
}

export function metacriticColorClass(score: number | null | undefined): string {
  if (score == null) return "bg-slate-700/80 text-slate-300 border-slate-600";
  if (score >= 75) return "bg-[#66cc33]/20 text-[#84e652] border-[#66cc33]/60";
  if (score >= 50) return "bg-[#ffcc33]/20 text-[#ffd85e] border-[#ffcc33]/60";
  return "bg-[#ff4d4d]/20 text-[#ff7070] border-[#ff4d4d]/60";
}

export function sourceLabel(source: string): string {
  switch (source) {
    case "steam":
      return "Steam";
    case "epic":
      return "Epic Games";
    case "gog":
      return "GOG";
    case "xbox":
      return "Xbox";
    case "riot":
      return "Riot Games";
    case "ubisoft":
      return "Ubisoft Connect";
    case "ea":
      return "EA App";
    case "battlenet":
      return "Battle.net";
    case "bsg":
      return "Battlestate";
    case "itch":
      return "itch.io";
    default:
      return "Harici";
  }
}

export function sourceBadgeClass(source: string): string {
  switch (source) {
    case "steam":
      return "bg-[#1b2838]/90 text-[#66c0f4] border-[#66c0f4]/30";
    case "epic":
      return "bg-[#1f1f24]/90 text-white border-white/25";
    case "gog":
      return "bg-[#4a1c6b]/90 text-[#d8a6ff] border-[#a855f7]/40";
    case "xbox":
      return "bg-[#103b1d]/90 text-[#6ee787] border-[#22c55e]/40";
    case "riot":
      return "bg-[#4a151b]/90 text-[#fda4af] border-[#f43f5e]/40";
    case "ubisoft":
      return "bg-[#132145]/90 text-[#8ab4ff] border-[#4f80ff]/40";
    case "ea":
      return "bg-[#4a1d14]/90 text-[#ff9c7a] border-[#ff6b4a]/40";
    case "battlenet":
      return "bg-[#0d2847]/90 text-[#5ec8ff] border-[#00aeff]/40";
    case "bsg":
      return "bg-[#2a241b]/90 text-[#e0b86c] border-[#c49a45]/40";
    case "itch":
      return "bg-[#4a1826]/90 text-[#ff8ca4] border-[#fa5c5c]/40";
    default:
      return "bg-[#14332a]/90 text-[#5eead4] border-[#2dd4bf]/30";
  }
}
