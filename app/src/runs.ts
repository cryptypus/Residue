import { useEffect, useRef, useState } from 'react';
import { api } from './api';
import { createStore } from './store';
import type { RunStage } from './types/RunStage';
import type { RunState } from './types/RunState';

/** What runs in the sandbox now. `source`: its tab. `most`: when it ends by itself, in seconds (0 = no limit). */
export interface Run { source: string; name: string; most: number }
export const runs = createStore<Run[]>([]);
export const begin = (run: Run): void => runs.set(now => [...now.filter(other => other.source !== run.source), run]);
export const over = (source: string): void => runs.set(now => now.filter(run => run.source !== source));
export async function goOn(source: string, seconds: number): Promise<void> {
  await api.sandbox_order({ source, order: { longer: seconds } });
  runs.set(now => now.map(run => run.source === source ? { ...run, most: seconds === 0 || run.most === 0 ? 0 : run.most + seconds } : run));
}

export interface Now { stage: RunStage; state: RunState; picture: number }
export const stages: Record<RunStage, string> = { waiting: 'Waiting for a free machine', preparing: 'Starting the machine', running: 'Running', closing: 'Collecting', over: 'Done' };

/** How a run goes, with its screen while somebody looks. */
export function useLive(source: string, isOn: boolean, every = 400): { now: Now | null; screen: string | null } {
  const [now, setNow] = useState<Now | null>(null), [screen, setScreen] = useState<string | null>(null);
  const seen = useRef(0);
  useEffect(() => {
    let isAsked = false, isOver = false;
    const look = async (): Promise<void> => {
      if (isAsked) return;
      isAsked = true;
      try {
        const next = await api.sandbox_now({ source });
        if (next && !isOver) {
          setNow(next);
          if (isOn && next.picture !== seen.current) { seen.current = next.picture; const picture = await api.sandbox_screen({ source }); if (!isOver && picture) setScreen(picture); }
        }
      } catch { /* The next look tells more. */ }
      isAsked = false;
    };
    const timer = setInterval(() => void look(), isOn ? every : 3000);
    void look();
    return () => { isOver = true; clearInterval(timer); };
  }, [source, isOn, every]);
  return { now, screen };
}
