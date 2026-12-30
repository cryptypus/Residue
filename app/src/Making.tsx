import { Check, Circle } from 'lucide-react';
import { useEffect } from 'react';
import { making, refreshMaking } from './arrival';
import { useStore } from './store';
import { clock } from './words';

/** What is done, what happens now, and what is left. */
export function Making({ title }: { title: string }) {
  const now = useStore(making);
  useEffect(() => {
    void refreshMaking();
    const timer = setInterval(() => void refreshMaking(), 1000);
    return () => clearInterval(timer);
  }, []);
  if (!now?.isBusy) return <p role="status" className="flex items-center gap-2"><span aria-hidden className="pulse size-2 rounded-full bg-accent" />{title}…</p>;
  return (
    <div className="w-full space-y-3">
      <div className="num flex items-center justify-between gap-4"><span className="font-semibold">{title}, about {now.percent}%</span><span className="text-quiet">{clock(now.seconds)}</span></div>
      <div role="progressbar" aria-label={title} aria-valuenow={now.percent} aria-valuemin={0} aria-valuemax={100} className="h-1.5 overflow-hidden rounded-full bg-line"><div className="h-full bg-accent transition-[width] duration-500" style={{ width: `${now.percent}%` }} /></div>
      <p role="status" className="sr-only">{now.step}</p>
      <ol aria-label="Steps" className="num space-y-1.5">{now.steps.map(({ name, seconds }, place) => {
        const isNow = place === now.at, isDone = place < now.at;
        return (
          <li key={name} aria-current={isNow ? 'step' : undefined} className={`flex gap-2.5 ${isNow ? '' : 'text-quiet'}`}>
            <span aria-hidden className="flex h-5 w-4 shrink-0 items-center justify-center">{isDone ? <Check className="size-4" strokeWidth={2} /> : isNow ? <span className="pulse size-2 rounded-full bg-accent" /> : <Circle className="size-2" strokeWidth={2.5} />}</span>
            <span className="min-w-0 flex-1"><span className={isNow ? 'font-medium' : ''}>{isNow ? now.step : name}</span>{isNow && now.detail && <span className="block text-small text-quiet">{now.detail}</span>}</span>
            {(isDone || isNow) && <span className="shrink-0 text-small text-quiet">{clock(seconds)}</span>}
          </li>
        );
      })}</ol>
    </div>
  );
}
