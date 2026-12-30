import type { LucideIcon } from 'lucide-react';
import { useEffect } from 'react';
import { createStore } from './store';

export interface Command { id: string; text: string; hint?: string; keys?: string; icon?: LucideIcon; image?: string | null; run: () => void }

/** Commands of whatever is on screen right now. */
export const offered = createStore<ReadonlyMap<string, Command[]>>(new Map());
export function useCommands(owner: string, commands: Command[], isOn: boolean): void {
  useEffect(() => {
    if (!isOn) return;
    offered.set(now => new Map(now).set(owner, commands));
    return () => offered.set(now => { const next = new Map(now); next.delete(owner); return next; });
  }, [owner, commands, isOn]);
}

/** How well letters fit a text when they may be apart, as in "nwrec" for "New recording". Null if they do not. */
export function fuzzy(letters: string, text: string): number | null {
  const wanted = letters.toLowerCase().replace(/\s+/g, ''), all = text.toLowerCase();
  if (!wanted) return 0;
  const whole = all.indexOf(letters.trim().toLowerCase());
  if (whole >= 0) return 1000 - whole - all.length / 100 + (whole === 0 || /\W/.test(all[whole - 1]!) ? 500 : 0);
  let score = 0, at = -1;
  for (const letter of wanted) {
    const next = all.indexOf(letter, at + 1);
    if (next < 0) return null;
    score += next === at + 1 ? 5 : next === 0 || /\W/.test(all[next - 1]!) ? 4 : 0;
    at = next;
  }
  return score - all.length / 100;
}
