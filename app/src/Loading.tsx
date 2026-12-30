import { useEffect, useState } from 'react';
import { Frame } from './Frame';
import { remembered } from './store';

/** The icon, drawn line by line. `isClean`: nothing is left behind in it. */
export const Mark = ({ className = '', isBusy = false, isClean = false }: { className?: string; isBusy?: boolean; isClean?: boolean }) => (
  <svg aria-hidden viewBox="0 0 64 64" className={`mark shrink-0 ${isClean ? 'clean' : ''} ${className}`}>
    <rect className="tile" width="64" height="64" rx="14" fill="#ececea" />
    {[[21, 29], [29, 29], [29, 21]].map(([x, y], place) => <rect key={place} className="bit" style={{ '--turn': place } as React.CSSProperties} x={x} y={y} width="6" height="6" rx="0.9" fill="#77777d" />)}
    <g className={isBusy ? 'lens' : ''}><circle className="ring" pathLength="1" cx="28" cy="28" r="16" fill="none" stroke="#1f1f22" strokeWidth="5" transform="rotate(45 28 28)" /><path className="grip-line" pathLength="1" d="M40 40l12 12" stroke="#1f1f22" strokeWidth="7" strokeLinecap="round" /></g>
  </svg>
);

const isStill = (): boolean => matchMedia('(prefers-reduced-motion: reduce)').matches || !remembered('animates', true);

/** Covers the window until everything it needs is there, and goes away by itself. */
export function Loading({ steps, isFirst, onGone }: { steps: [string, boolean][]; isFirst: boolean; onGone: () => void }) {
  const [isSeen, setSeen] = useState(isStill), [isLate, setLate] = useState(false);
  const isDone = isLate || steps.every(([, isThere]) => isThere), isLeaving = isDone && isSeen;
  useEffect(() => {
    const seen = setTimeout(() => setSeen(true), isFirst ? 2200 : 1000), late = setTimeout(() => setLate(true), 8000);
    return () => { clearTimeout(seen); clearTimeout(late); };
  }, [isFirst]);
  useEffect(() => { if (!isLeaving) return; const timer = setTimeout(onGone, isStill() ? 0 : 350); return () => clearTimeout(timer); }, [isLeaving, onGone]);
  const there = steps.filter(([, isThere]) => isThere).length;
  return (
    <div className={`fixed inset-0 z-50 flex flex-col bg-bg transition-opacity duration-300 ${isLeaving ? 'opacity-0' : ''}`}>
      <div data-tauri-drag-region className="flex h-12 shrink-0 justify-end"><Frame /></div>
      <div data-tauri-drag-region className="flex flex-1 flex-col items-center justify-center pb-12">
        <Mark isBusy className="size-28" /><p className="rise mt-7 text-big font-semibold" style={{ '--wait': '0.75s' } as React.CSSProperties}>Residue</p>
        <div role="progressbar" aria-label="Loading" aria-valuenow={there} aria-valuemin={0} aria-valuemax={steps.length} className="rise mt-7 h-1 w-48 overflow-hidden rounded-full bg-line" style={{ '--wait': '0.95s' } as React.CSSProperties}><div className="h-full rounded-full bg-accent transition-[width] duration-500" style={{ width: `${there / steps.length * 100}%` }} /></div>
        <p role="status" className="rise mt-3 h-5 text-small text-quiet" style={{ '--wait': '0.95s' } as React.CSSProperties}>{steps.find(([, isThere]) => !isThere)?.[0] ?? 'Ready'}</p>
      </div>
    </div>
  );
}
