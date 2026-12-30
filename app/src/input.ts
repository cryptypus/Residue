import type { Order } from './api';

let last: { x: number; y: number } | null = null;
if (typeof window !== 'undefined') for (const kind of ['pointermove', 'pointerdown'] as const) window.addEventListener(kind, event => { last = { x: event.screenX, y: event.screenY }; }, true);
/** False if something only appeared under a mouse that lies still. */
export const hasMoved = ({ screenX, screenY }: { screenX: number; screenY: number }): boolean => last !== null && (last.x !== screenX || last.y !== screenY);

/** Sends one after the other, so that letters keep their order. Of the places the mouse was, only the last one counts. */
export function inTurn(send: (order: Order) => Promise<void>, onError: (why: unknown) => void): (order: Order) => void {
  const waiting: Order[] = [];
  let isBusy = false;
  const go = async (): Promise<void> => {
    isBusy = true;
    for (let next; (next = waiting.shift());) try { await send(next); } catch (why) { waiting.length = 0; onError(why); }
    isBusy = false;
  };
  return order => {
    if ('move' in order && waiting.length > 0 && 'move' in waiting.at(-1)!) waiting.pop();
    waiting.push(order);
    if (!isBusy) void go();
  };
}

/** Keys that are no letters, as Windows numbers them. */
const special: Record<string, number> = { Enter: 13, Escape: 27, Tab: 9, Backspace: 8, Delete: 46, Insert: 45, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Home: 36, End: 35, PageUp: 33, PageDown: 34, ContextMenu: 93, ' ': 32, ...Object.fromEntries(Array.from({ length: 12 }, (_, index) => [`F${index + 1}`, 112 + index])) };
type Press = Pick<KeyboardEvent, 'key' | 'keyCode' | 'ctrlKey' | 'altKey' | 'shiftKey'> & { isAltGraph: boolean };
/** What a key means inside, or null if it means nothing there alone. */
export function orderOf({ key, keyCode, ctrlKey, altKey, shiftKey, isAltGraph }: Press): Order | null {
  const code = special[key], isLetter = key.length === 1;
  // AltGr writes signs such as @, and counts as Ctrl and Alt.
  const [ctrl, alt] = isAltGraph && isLetter ? [false, false] : [ctrlKey, altKey];
  const held = [...(ctrl ? [17] : []), ...(alt ? [18] : []), ...(shiftKey ? [16] : [])];
  if (ctrl || alt) return code || isLetter && keyCode ? { keys: [...held, code ?? keyCode] } : null;
  if (key === ' ') return { text: ' ' };
  if (code) return shiftKey ? { keys: [16, code] } : { key: code };
  return isLetter ? { text: key } : null;
}
