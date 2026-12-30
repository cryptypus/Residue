import { Maximize2, Minus, Plus } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { IconButton } from './ui';

const steps = [0.4, 0.55, 0.7, 0.85, 1, 1.25, 1.5];
const near = (zoom: number): number => Math.min(1.5, Math.max(0.4, zoom));

/** A drawing that can be made larger and smaller, also with Ctrl and the wheel. */
export function useZoom(size: { width: number; height: number } | null): { area: RefObject<HTMLDivElement | null>; zoom: number; buttons: ReactNode; frame: (drawing: ReactNode) => ReactNode } {
  const [zoom, setZoom] = useState(1);
  const area = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = area.current;
    if (!box) return;
    const turn = (event: WheelEvent): void => { if (!event.ctrlKey) return; event.preventDefault(); setZoom(now => near(now * (event.deltaY > 0 ? 0.9 : 1.1))); };
    box.addEventListener('wheel', turn, { passive: false });
    return () => box.removeEventListener('wheel', turn);
  }, [size === null]);
  const toFit = (): void => { const box = area.current; if (box && size) setZoom(Math.min(1, near(Math.min(box.clientWidth / size.width, box.clientHeight / size.height)))); };
  return {
    area, zoom,
    buttons: <><IconButton icon={Minus} label="Smaller" onClick={() => setZoom(now => [...steps].reverse().find(step => step < now - 0.01) ?? 0.4)} /><span role="status" className="num w-10 text-center text-small text-quiet">{Math.round(zoom * 100)}%</span><IconButton icon={Plus} label="Larger" onClick={() => setZoom(now => steps.find(step => step > now + 0.01) ?? 1.5)} /><IconButton icon={Maximize2} label="Fit" onClick={toFit} /></>,
    frame: drawing => size && <div style={{ width: size.width * zoom, height: size.height * zoom }}><div className="relative origin-top-left" style={{ width: size.width, height: size.height, transform: `scale(${zoom})` }}>{drawing}</div></div>,
  };
}
