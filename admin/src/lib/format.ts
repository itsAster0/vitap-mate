export function formatDateTime(unixSecs: number | null | undefined): string {
  if (!unixSecs) return "—";
  return new Date(unixSecs * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatRelative(unixSecs: number | null | undefined): string {
  if (!unixSecs) return "—";
  const diff = Math.floor(Date.now() / 1000) - unixSecs;
  if (diff < 0) {
    const ahead = -diff;
    if (ahead < 60) return `in ${ahead}s`;
    if (ahead < 3600) return `in ${Math.round(ahead / 60)}m`;
    if (ahead < 86400) return `in ${Math.round(ahead / 3600)}h`;
    return `in ${Math.round(ahead / 86400)}d`;
  }
  if (diff < 60) return `${diff}s ago`;
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  return `${Math.floor(diff / 86400)}d ago`;
}

/** Converts a relative duration input like "30m", "6h", "2d" into unix seconds in the future. */
export function parseDurationToUnix(raw: string): number | null {
  const trimmed = raw.trim().toLowerCase();
  if (!trimmed) return null;
  const match = /^(\d+)\s*([mhd])$/.exec(trimmed);
  if (!match) return null;
  const n = Number(match[1]);
  if (!Number.isFinite(n) || n <= 0) return null;
  const mult = match[2] === "m" ? 60 : match[2] === "h" ? 3600 : 86400;
  return Math.floor(Date.now() / 1000) + n * mult;
}

/** Reads a File as pure base64 (without the `data:...;base64,` prefix). */
export function fileToBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("Could not read file."));
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const comma = result.indexOf(",");
      resolve(comma >= 0 ? result.slice(comma + 1) : result);
    };
    reader.readAsDataURL(file);
  });
}

export function errorMessage(err: unknown): string {
  if (err && typeof err === "object") {
    const maybeData = (err as { data?: unknown }).data;
    if (maybeData && typeof maybeData === "object") {
      const msg = (maybeData as { error?: unknown }).error;
      if (typeof msg === "string" && msg.trim()) return msg;
    }
    if (err instanceof Error && err.message) return err.message;
  }
  return "Something went wrong.";
}
