// The backend sends UTC timestamps as ISO 8601 with a "Z" (2026-12-22T16:56:01Z).
// Everything shown to the user is formatted in their locale and time zone.

export function parseTs(iso: string | null | undefined): Date | null {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d;
}

/** "Dec 22, 2026, 4:56 PM" (shape depends on the user's locale). */
export function formatDateTime(iso: string | null | undefined): string {
  const d = parseTs(iso);
  return d ? new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(d) : "";
}

/** "Dec 22, 2026" */
export function formatDate(iso: string | null | undefined): string {
  const d = parseTs(iso);
  return d ? new Intl.DateTimeFormat(undefined, { dateStyle: "medium" }).format(d) : "";
}

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ["year", 365 * 24 * 3600],
  ["month", 30 * 24 * 3600],
  ["week", 7 * 24 * 3600],
  ["day", 24 * 3600],
  ["hour", 3600],
  ["minute", 60],
];

/** "3 days ago", "yesterday", "now". Pass `now` so callers can re-render on a timer. */
export function formatRelative(iso: string | null | undefined, now: number = Date.now()): string {
  const d = parseTs(iso);
  if (!d) return "";
  const seconds = Math.round((d.getTime() - now) / 1000);
  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  const abs = Math.abs(seconds);
  if (abs < 45) return rtf.format(0, "second");
  for (const [unit, size] of UNITS) {
    if (abs >= size) return rtf.format(Math.round(seconds / size), unit);
  }
  return rtf.format(Math.round(seconds / 60), "minute");
}

/** Value for an `<input type="datetime-local">`, `days` from now at the given local hour. */
export function localInputValue(days: number, hour = 9, from: Date = new Date()): string {
  const d = new Date(from.getFullYear(), from.getMonth(), from.getDate() + days, hour, 0, 0);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** A `datetime-local` value is in the user's time zone; the backend wants UTC ISO 8601. */
export function localInputToIso(value: string): string {
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) throw new Error("Pick a valid date and time.");
  return d.toISOString();
}
