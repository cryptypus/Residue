/** "2:30", "5" and "5 min" are minutes, "30 s" is seconds, "1 h" an hour, "0" or "no limit" unlimited. Null if it is none of them. */
export function secondsOf(text: string): number | null {
  if (/^\s*(?:0+|no\s*limit|unlimited|none|∞)\s*$/i.test(text)) return 0;
  const found = /^\s*(?:(\d{1,2}):(\d{2})|(\d+(?:[.,]\d+)?)\s*(s|sec|seconds?|m|min|minutes?|h|hours?)?)\s*$/i.exec(text);
  if (!found) return null;
  const unit = found[4]?.[0]?.toLowerCase() ?? 'm';
  const seconds = found[1] !== undefined ? Number(found[1]) * 60 + Number(found[2]) : Number(found[3]!.replace(',', '.')) * (unit === 's' ? 1 : unit === 'h' ? 3600 : 60);
  return Math.min(LONGEST, Math.max(SHORTEST, Math.round(seconds)));
}
export const SHORTEST = 5, LONGEST = 3600;
/** One step up or down: small ones for short times. 0 means no limit. */
export function stepped(seconds: number, up: boolean): number {
  if (seconds === 0) return up ? 0 : LONGEST;
  const size = (up ? seconds : seconds - 1) < 120 ? 30 : (up ? seconds : seconds - 1) < 600 ? 60 : 300;
  return Math.min(LONGEST, Math.max(SHORTEST, up ? (Math.floor(seconds / size) + 1) * size : (Math.ceil(seconds / size) - 1) * size));
}
