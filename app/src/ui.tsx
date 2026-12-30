import { AppWindow, BadgeCheck, File, Folder, KeyRound, Search, ShieldAlert, ShieldQuestion, Tag, X, type LucideIcon } from 'lucide-react';
import { createContext, useContext, useEffect, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from 'react';
import { api, type Signature } from './api';
import { look, panelLimits, setLook, usual, type PanelSize } from './look';
import { useStore } from './store';
import { choiceName } from './words';

const looks = {
  main: 'forced-color-adjust-none border-accent bg-accent px-4 font-semibold text-on-accent shadow-xs hover:brightness-95 active:brightness-90',
  normal: 'border-edge bg-surface px-3 hover:bg-hover active:bg-chosen',
  quiet: 'border-transparent px-2 hover:bg-hover active:bg-chosen',
};

export function Button({ look = 'normal', icon: Icon, children, className = '', ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { look?: keyof typeof looks; icon?: LucideIcon }) {
  return (
    <button type="button" {...rest} className={`inline-flex min-h-8 shrink-0 items-center gap-2 rounded-md border py-1 transition-[color,background-color,border-color,transform] duration-100 active:scale-[0.98] disabled:pointer-events-none disabled:opacity-60 ${looks[look]} ${className}`}>
      {Icon && <Icon aria-hidden className="size-4 shrink-0" strokeWidth={1.75} />}{children}
    </button>
  );
}

export function IconButton({ icon: Icon, label, className = '', ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { icon: LucideIcon; label: string }) {
  return <button type="button" aria-label={label} title={label} {...rest} className={`flex size-8 shrink-0 items-center justify-center rounded-md transition-colors duration-100 hover:bg-hover active:bg-chosen ${className}`}><Icon aria-hidden className="size-4" strokeWidth={1.75} /></button>;
}

/** Into sight within its own group. The page around it stays where it is. */
function bringIn(button: HTMLElement | null): void {
  const group = button?.closest('[role="radiogroup"]');
  if (!button || !group) return;
  const own = button.getBoundingClientRect(), all = group.getBoundingClientRect();
  group.scrollLeft += Math.min(0, own.left - all.left) + Math.max(0, own.right - all.right);
  group.scrollTop += Math.min(0, own.top - all.top) + Math.max(0, own.bottom - all.bottom);
}

/** One Tab stop, arrow keys to move. */
export function Choice<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: { value: T; text: ReactNode }[]; onChange: (value: T) => void }) {
  const chosen = useRef<HTMLButtonElement>(null);
  // There may be more than fit.
  useEffect(() => { bringIn(chosen.current); }, [value]);
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex max-w-full overflow-x-auto whitespace-nowrap rounded-md border border-edge [scrollbar-width:none]" onKeyDown={event => {
      const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
      if (!step) return;
      event.preventDefault();
      const next = (options.findIndex(option => option.value === value) + step + options.length) % options.length;
      onChange(options[next]!.value);
      (event.currentTarget.children[next] as HTMLElement).focus();
    }}>
      {options.map(option => (
        <button key={option.value} ref={option.value === value ? chosen : null} type="button" role="radio" aria-checked={option.value === value} tabIndex={option.value === value || (option === options[0] && !options.some(other => other.value === value)) ? 0 : -1} onClick={() => onChange(option.value)}
          className={`inside h-7.5 border-r border-line px-3 transition-colors duration-100 first:rounded-l-[5px] last:rounded-r-[5px] last:border-0 ${option.value === value ? 'bg-chosen font-semibold' : 'hover:bg-hover'}`}>{option.text}</button>
      ))}
    </div>
  );
}

export interface ViewOf<T extends string> { value: T; text: string; count?: number | null }
/** What there is to look at, in groups: beside it, or above it in a narrow window. One Tab stop, arrow keys to move. */
export function Views<T extends string>({ value, groups, onChange }: { value: T; groups: ViewOf<T>[][]; onChange: (value: T) => void }) {
  const all = groups.flat(), chosen = useRef<HTMLButtonElement>(null);
  useEffect(() => { bringIn(chosen.current); }, [value]);
  return (
    <div role="radiogroup" aria-label="View" className="panel views-rail relative flex shrink-0 overflow-auto border-b border-line px-[calc(var(--pad)-0.75rem)] [scrollbar-width:none] side:flex-col side:border-r side:border-b-0 side:px-2 side:py-3" onKeyDown={event => {
      const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key];
      if (!step) return;
      event.preventDefault();
      const next = all[(all.findIndex(view => view.value === value) + step + all.length) % all.length]!;
      onChange(next.value);
      event.currentTarget.querySelector<HTMLElement>(`[data-view="${next.value}"]`)?.focus();
    }}>
      <Grip of="viewsWidth" side="right" className="hidden side:block" />
      {groups.map((group, place) => <div key={place} role="presentation" className="flex shrink-0 border-line side:flex-col side:gap-0.5 side:not-first:mt-2 side:not-first:border-t side:not-first:pt-2">{group.map(view => (
        <button key={view.value} ref={view.value === value ? chosen : null} type="button" role="radio" data-view={view.value} aria-checked={view.value === value} tabIndex={view.value === value ? 0 : -1} onClick={() => onChange(view.value)}
          className={`inside flex h-10 items-center justify-between gap-2 border-b-2 px-3 text-left whitespace-nowrap transition-colors duration-100 side:h-8 side:rounded-md side:border-0 ${view.value === value ? 'border-accent font-semibold side:bg-chosen' : 'border-transparent hover:bg-hover'}`}>{view.text}{' '}{view.count != null && <span className="num text-small font-normal text-quiet">{view.count.toLocaleString()}</span>}</button>
      ))}</div>)}
    </div>
  );
}

export function Check({ label, checked, onChange }: { label: string; checked: boolean | 'some'; onChange: (checked: boolean) => void }) {
  return (
    <input type="checkbox" aria-label={label} checked={checked === true} ref={box => { if (box) box.indeterminate = checked === 'some'; }} onChange={event => onChange(event.target.checked)}
      />
  );
}

export const kinds = { file: File, folder: Folder, key: KeyRound, value: Tag };

export function Figure({ icon: Icon, value, text, isWarn = false }: { icon: LucideIcon; value: string; text: string; isWarn?: boolean }) {
  return (
    <li className="flex items-center gap-3"><Icon aria-hidden className={`size-6 ${isWarn ? 'text-warn' : 'text-accent'}`} strokeWidth={1.5} />
      <span><span className="block text-title font-semibold">{value}</span><span className="block text-small whitespace-nowrap text-quiet">{text}</span></span></li>
  );
}

const levels = ['info', 'low', 'medium', 'high', 'critical'] as const;
/** More bars, more serious. */
export const Level = ({ level, text }: { level: typeof levels[number]; text?: string }) => {
  const reached = levels.indexOf(level), isHigh = reached > 2;
  return <span className={`inline-flex items-center gap-2 ${isHigh ? 'text-warn' : reached < 2 ? 'text-quiet' : ''}`}><span aria-hidden className="flex items-end gap-0.5">{levels.map((name, place) => <span key={name} className={`w-0.75 rounded-t-xs ${place <= reached ? 'bg-current' : 'bg-line'}`} style={{ height: 4 + place * 2 }} />)}</span>{text ?? choiceName(level)}</span>;
};

export function Find({ label, value, onChange, className = '' }: { label: string; value: string; onChange: (value: string) => void; className?: string }) {
  return (
    <span className={`relative inline-flex items-center ${className}`}><Search aria-hidden className="absolute left-2.5 size-4 text-quiet" strokeWidth={1.75} />
      <input type="text" data-find aria-label={label} placeholder={label} value={value} spellCheck={false} onChange={event => onChange(event.target.value)} className="h-8 w-full rounded-md border border-edge bg-bg pr-2 pl-8 transition-colors duration-100 placeholder:text-quiet hover:border-text/60" /></span>
  );
}

/** Around everything whose paths are not those of this PC. */
export const Foreign = createContext(false);
const known = new Map<string, Promise<string | null>>();
/** The program's own icon, or a plain window. */
export function AppIcon({ path: given, className = 'size-6' }: { path: string | null; className?: string }) {
  const path = useContext(Foreign) ? null : given;
  const [image, setImage] = useState<string | null>(null);
  useEffect(() => {
    let isOver = false;
    setImage(null);
    if (path) {
      if (!known.has(path)) known.set(path, api.icon({ path }).catch(() => null));
      void known.get(path)!.then(found => { if (!isOver) setImage(found); });
    }
    return () => { isOver = true; };
  }, [path]);
  return image ? <img src={image} alt="" className={`shrink-0 ${className}`} /> : <AppWindow aria-hidden className={`shrink-0 text-quiet ${className}`} strokeWidth={1.25} />;
}


const signatures = {
  valid: [BadgeCheck, 'text-text', 'Signed'], invalid: [ShieldAlert, 'text-warn', 'Signature is not valid'],
  unsigned: [ShieldQuestion, 'text-warn', 'Not signed'], unknown: [ShieldQuestion, 'text-quiet', 'Signature not checked'],
} as const;
export function Signed({ signature, signer }: { signature: Signature; signer: string | null }) {
  const [Icon, look, words] = signatures[signature];
  return <span className={`inline-flex items-center gap-1 ${look}`}><Icon aria-hidden className="size-4" strokeWidth={1.75} />{signer ? `Signed by ${signer}` : words}</span>;
}

/** The top of a tab: what it is about, and what can be done. */
export function Head({ icon, title, hint, children }: { icon: ReactNode; title: string; hint: ReactNode; children?: ReactNode }) {
  return (
    <div className="panel flex shrink-0 flex-wrap items-center gap-4 border-b border-line px-(--pad) py-(--head)">
      {icon}<div className="min-w-40 flex-1"><h2 className="truncate text-title font-semibold" title={title}>{title}</h2><div className="num mt-0.5 flex flex-wrap items-center gap-x-3 text-quiet">{hint}</div></div>
      <div className="flex flex-wrap items-center gap-2">{children}</div>
    </div>
  );
}

/** What is known about the row that was picked, next to the table. */
export function Pane({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  return (
    <aside aria-label="Details" className="details relative flex shrink-0 flex-col border-l border-line" onKeyDown={event => { if (event.key === 'Escape') onClose(); }}><Grip of="detailsWidth" side="left" className="grip-v" /><Grip of="detailsHeight" side="top" className="grip-h hidden" />
      <div className="flex h-14 shrink-0 items-center gap-2 border-b border-line pr-3 pl-5"><h3 className="min-w-0 flex-1 truncate font-semibold" title={title}>{title}</h3><IconButton icon={X} label="Close details" onClick={onClose} /></div>
      <div role="region" aria-label="About it" tabIndex={0} className="inside copy min-h-0 flex-1 overflow-y-auto px-5 py-4 text-small">{children}</div>
    </aside>
  );
}

const gripLabels: Record<PanelSize, string> = { listWidth: 'Width of the list', detailsWidth: 'Width of the details', viewsWidth: 'Width of the views', detailsHeight: 'Height of the details', codeWidth: 'Width of the function view', splitRatio: 'Split tab width' };

/** Drags the edge of a panel. Double-click resets to the default size. */
export function Grip({ of, side, className = '' }: { of: Exclude<PanelSize, 'splitRatio'>; side: 'left' | 'right' | 'top' | 'bottom'; className?: string }) {
  const value = useStore(look)[of], [low, high] = panelLimits[of];
  const [isDragging, setDragging] = useState(false);
  const isHorizontal = side === 'top' || side === 'bottom';
  const by = side === 'right' || side === 'bottom' ? 1 : -1;
  const set = (next: number): void => setLook({ [of]: Math.round(Math.min(high, Math.max(low, next))) });
  const edge = side === 'right' ? 'inset-y-0 right-0 w-1 cursor-col-resize' : side === 'left' ? 'inset-y-0 left-0 w-1 cursor-col-resize' : side === 'top' ? 'inset-x-0 top-0 h-1 cursor-row-resize' : 'inset-x-0 bottom-0 h-1 cursor-row-resize';
  return <div role="separator" aria-orientation={isHorizontal ? 'horizontal' : 'vertical'} aria-label={gripLabels[of]} aria-valuenow={value} aria-valuemin={low} aria-valuemax={high} tabIndex={0} title="Drag to resize, double-click to reset"
    className={`grip absolute z-20 touch-none transition-colors duration-100 focus-visible:bg-accent ${isDragging ? 'bg-accent' : 'hover:bg-edge'} ${edge} ${className}`}
    onDoubleClick={() => setLook({ [of]: usual[of] })}
    onKeyDown={event => { const keys: Record<string, number> = isHorizontal ? { ArrowUp: -24, ArrowDown: 24 } : { ArrowLeft: -24, ArrowRight: 24 }; const step = keys[event.key]; if (step) { event.preventDefault(); set(value + step * by); } }}
    onPointerDown={event => {
      event.preventDefault();
      const from = isHorizontal ? event.clientY : event.clientX, handle = event.currentTarget, parent = handle.parentElement!, was = isHorizontal ? parent.offsetHeight : parent.offsetWidth;
      setDragging(true);
      document.body.style.cursor = isHorizontal ? 'row-resize' : 'col-resize';
      handle.setPointerCapture(event.pointerId);
      const drag = (now: PointerEvent): void => set(was + ((isHorizontal ? now.clientY : now.clientX) - from) * by);
      const end = (): void => {
        handle.removeEventListener('pointermove', drag);
        document.body.style.cursor = '';
        setDragging(false);
      };
      handle.addEventListener('pointermove', drag);
      handle.addEventListener('lostpointercapture', end, { once: true });
    }} />;
}

/** A button that opens something small below it. */
export function Menu({ icon, label, badge, children }: { icon: LucideIcon; label: string; badge?: number; children: ReactNode }) {
  const [isOpen, setIsOpen] = useState(false);
  const all = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!isOpen) return;
    const away = (event: Event): void => { if (!all.current?.contains(event.target as Node)) setIsOpen(false); };
    document.addEventListener('pointerdown', away);
    document.addEventListener('focusin', away);
    return () => { document.removeEventListener('pointerdown', away); document.removeEventListener('focusin', away); };
  }, [isOpen]);
  return (
    <div ref={all} className="relative" onKeyDown={event => { if (event.key === 'Escape' && isOpen) { event.stopPropagation(); setIsOpen(false); all.current?.querySelector('button')?.focus(); } }}>
      <button type="button" aria-label={badge ? `${badge} ${label}` : label} title={label} aria-expanded={isOpen} onClick={() => setIsOpen(!isOpen)} className={`relative flex size-8 items-center justify-center rounded-md transition-colors duration-100 hover:bg-hover ${isOpen || badge ? 'bg-chosen' : ''}`}>
        <IconOf icon={icon} />{badge ? <span className="num absolute -top-1 -right-1 min-w-4 rounded-full bg-accent px-1 text-center text-[0.6875rem]/4 font-semibold text-on-accent">{badge}</span> : null}
      </button>
      {isOpen && <div role="group" aria-label={label} className="arrive absolute top-9 right-0 z-20 max-h-96 w-64 overflow-y-auto rounded-lg border border-edge bg-bg p-3 shadow-xl">{children}</div>}
    </div>
  );
}
const IconOf = ({ icon: Icon }: { icon: LucideIcon }) => <Icon aria-hidden className="size-4" strokeWidth={1.75} />;
