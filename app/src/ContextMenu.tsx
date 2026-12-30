import { Box, CheckSquare, Clipboard, Command, Copy, FileSearch, FolderOpen, FolderSearch, History, Link, Plus, Scissors, Search, Settings, Terminal, type LucideIcon } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { api } from './api';
import { consoleOn, toggleConsole } from './console';
import { detectSelection, type Detected } from './context';
import { spoken, useKeys } from './keys';
import { openSettings } from './Settings';
import { chooseFiles } from './Side';
import { useStore } from './store';
import { askAll, open, openFiles, openInSandbox, openLink, openSandboxLink } from './tabs';

type Editable = HTMLInputElement | HTMLTextAreaElement;
type Item = { kind: 'action'; id: string; text: string; icon: LucideIcon; keys?: string; run: () => void } | { kind: 'sep'; id: string };

interface MenuState {
  x: number;
  y: number;
  detected: Detected | null;
  editable: Editable | null;
  hasTableSearch: boolean;
  canSelectAll: boolean;
  isForeign: boolean;
}

function isEditable(node: EventTarget | null): node is Editable {
  if (node instanceof HTMLTextAreaElement) return true;
  if (node instanceof HTMLInputElement) return !['checkbox', 'radio', 'button', 'submit', 'reset', 'file', 'range', 'color'].includes(node.type);
  return false;
}

function selectedText(editable: Editable | null): string {
  if (editable) {
    const start = editable.selectionStart ?? 0, end = editable.selectionEnd ?? 0;
    return end > start ? editable.value.slice(start, end) : '';
  }
  return window.getSelection()?.toString() ?? '';
}

function setReactValue(input: Editable, value: string): void {
  const proto = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(input, value);
  input.dispatchEvent(new Event('input', { bubbles: true }));
}

function visibleFindInput(): HTMLInputElement | null {
  const fields = [...document.querySelectorAll<HTMLInputElement>('[data-find]')].filter(field => field.offsetParent);
  return fields.find(field => field.closest('main')) ?? fields[0] ?? null;
}

function searchInTable(text: string): void {
  const field = visibleFindInput();
  if (!field) return;
  setReactValue(field, text);
  field.focus();
  field.select();
}

function isLocalPath(path: string): boolean {
  return /^[a-zA-Z]:[\\/]/.test(path);
}

/** Global custom right-click context menu with smart selection detection. */
export function ContextMenu({ isDisabled, onCommands }: { isDisabled: boolean; onCommands: () => void }) {
  const [state, setState] = useState<MenuState | null>(null);
  const [active, setActive] = useState(0);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const keys = useKeys();
  const isConsole = useStore(consoleOn);

  useEffect(() => {
    if (isDisabled) { setState(null); return; }
    const onContext = (event: MouseEvent): void => {
      // Leave views that handle right-clicks themselves (such as the live sandbox screen) alone.
      if (event.defaultPrevented) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('[data-context-menu]')) { event.preventDefault(); return; }
      event.preventDefault();
      const editable = isEditable(target) ? target : null;
      const raw = selectedText(editable);
      const detected = detectSelection(raw);
      const canSelectAll = Boolean(editable || target?.closest('.copy'));
      const isForeign = Boolean(target?.closest('[data-foreign]'));
      setState({ x: event.clientX, y: event.clientY, detected, editable, hasTableSearch: Boolean(visibleFindInput()), canSelectAll, isForeign });
      setActive(0);
      setPlace(null);
    };
    const close = (): void => setState(null);
    const onDown = (event: PointerEvent): void => {
      if (!(event.target as Element | null)?.closest('[data-context-menu]')) setState(null);
    };
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') setState(null);
    };
    window.addEventListener('contextmenu', onContext);
    window.addEventListener('pointerdown', onDown, true);
    window.addEventListener('keydown', onKey);
    window.addEventListener('blur', close);
    window.addEventListener('resize', close);
    return () => {
      window.removeEventListener('contextmenu', onContext);
      window.removeEventListener('pointerdown', onDown, true);
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('blur', close);
      window.removeEventListener('resize', close);
    };
  }, [isDisabled]);

  useLayoutEffect(() => {
    if (!state || !menuRef.current) return;
    const box = menuRef.current.getBoundingClientRect();
    const pad = 8;
    const left = Math.max(pad, Math.min(state.x, window.innerWidth - box.width - pad));
    const top = Math.max(pad, Math.min(state.y, window.innerHeight - box.height - pad));
    setPlace({ left, top });
    menuRef.current.focus();
  }, [state]);

  if (!state) return null;

  const { detected, editable, hasTableSearch, canSelectAll, isForeign } = state;
  const items: Item[] = [];
  const pushSep = (): void => { if (items.length > 0 && items.at(-1)?.kind !== 'sep') items.push({ kind: 'sep', id: `sep-${items.length}` }); };
  const close = (): void => setState(null);
  const copy = (text: string): void => { void navigator.clipboard.writeText(text).catch(() => {}); };

  if (editable) {
    const start = editable.selectionStart ?? 0, end = editable.selectionEnd ?? 0, hasSel = end > start;
    const canEdit = !editable.readOnly && !editable.disabled;
    if (hasSel && canEdit) {
      items.push({ kind: 'action', id: 'cut', text: 'Cut', icon: Scissors, keys: 'Ctrl X', run: () => { copy(editable.value.slice(start, end)); setReactValue(editable, editable.value.slice(0, start) + editable.value.slice(end)); editable.focus(); editable.setSelectionRange(start, start); } });
    }
    if (hasSel) {
      items.push({ kind: 'action', id: 'copy', text: 'Copy', icon: Copy, keys: 'Ctrl C', run: () => copy(editable.value.slice(start, end)) });
    }
    if (canEdit) {
      items.push({ kind: 'action', id: 'paste', text: 'Paste', icon: Clipboard, keys: 'Ctrl V', run: () => { void navigator.clipboard.readText().then(clip => { setReactValue(editable, editable.value.slice(0, start) + clip + editable.value.slice(end)); editable.focus(); const at = start + clip.length; editable.setSelectionRange(at, at); }, () => {}); } });
    }
    if (editable.value.length > 0) {
      items.push({ kind: 'action', id: 'selectAll', text: 'Select all', icon: CheckSquare, keys: 'Ctrl A', run: () => { editable.focus(); editable.select(); } });
    }
  } else if (detected) {
    items.push({ kind: 'action', id: 'copy', text: 'Copy', icon: Copy, keys: 'Ctrl C', run: () => copy(detected.value) });
  }

  if (detected) {
    pushSep();
    if ((detected.kind === 'url' || detected.kind === 'ip') && detected.url) {
      items.push({ kind: 'action', id: 'sandbox-link', text: 'Open in sandbox', icon: Link, run: () => openSandboxLink(detected.url!) });
    }
    if (detected.kind === 'path' && !isForeign && isLocalPath(detected.value)) {
      items.push({ kind: 'action', id: 'analyze-path', text: 'Analyze file', icon: FileSearch, run: () => openFiles([detected.value]) });
      items.push({ kind: 'action', id: 'sandbox-path', text: 'Run in sandbox', icon: Box, run: () => openInSandbox([detected.value]) });
      items.push({ kind: 'action', id: 'show-path', text: 'Show in Explorer', icon: FolderOpen, run: () => { void api.show_path({ path: detected.value }).catch(() => {}); } });
    }
    if (hasTableSearch) {
      items.push({ kind: 'action', id: 'search-table', text: 'Search in table', icon: Search, run: () => searchInTable(detected.search) });
    }
    items.push({ kind: 'action', id: 'search-all', text: 'Search all recordings', icon: History, run: () => askAll(detected.query) });
  } else if (!editable) {
    if (canSelectAll) {
      items.push({ kind: 'action', id: 'selectAll', text: 'Select all', icon: CheckSquare, keys: 'Ctrl A', run: () => { const region = document.elementFromPoint(state.x, state.y)?.closest('.copy'); if (region) { const range = document.createRange(); range.selectNodeContents(region); const sel = window.getSelection(); sel?.removeAllRanges(); sel?.addRange(range); } } });
      pushSep();
    }
    items.push({ kind: 'action', id: 'commands', text: 'Commands…', icon: Command, keys: spoken(keys('everything')), run: onCommands });
    items.push({ kind: 'action', id: 'open-file', text: 'Open file…', icon: FolderSearch, keys: spoken(keys('open')), run: chooseFiles });
    items.push({ kind: 'action', id: 'open-link', text: 'Open link in sandbox', icon: Link, run: () => openLink() });
    items.push({ kind: 'action', id: 'new-rec', text: 'New recording', icon: Plus, keys: spoken(keys('record')), run: () => open({ kind: 'install', path: null }) });
    pushSep();
    items.push({ kind: 'action', id: 'console', text: isConsole ? 'Hide console' : 'Show console', icon: Terminal, run: () => { void toggleConsole().catch(() => {}); } });
    items.push({ kind: 'action', id: 'settings', text: 'Settings', icon: Settings, keys: spoken(keys('settings')), run: () => openSettings('general') });
  }

  const actions = items.filter((item): item is Extract<Item, { kind: 'action' }> => item.kind === 'action');
  const current = Math.min(active, Math.max(0, actions.length - 1));
  const invoke = (item: Extract<Item, { kind: 'action' }> | undefined): void => { close(); item?.run(); };
  const preview = detected ? (detected.value.length > 34 ? `${detected.value.slice(0, 34)}…` : detected.value) : '';

  return (
    <div ref={menuRef} data-context-menu role="menu" aria-label={detected ? `${detected.label} actions` : 'Menu'} tabIndex={-1}
      style={place ? { left: place.left, top: place.top } : { left: state.x, top: state.y, opacity: 0 }}
      onKeyDown={event => {
        if (event.key === 'Escape') { event.preventDefault(); close(); return; }
        if (event.key === 'ArrowDown') { event.preventDefault(); setActive((current + 1) % actions.length); }
        else if (event.key === 'ArrowUp') { event.preventDefault(); setActive((current - 1 + actions.length) % actions.length); }
        else if (event.key === 'Home') { event.preventDefault(); setActive(0); }
        else if (event.key === 'End') { event.preventDefault(); setActive(actions.length - 1); }
        else if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); invoke(actions[current]); }
      }}
      className="arrive fixed z-50 min-w-56 max-w-80 rounded-lg border border-edge bg-bg p-1.5 text-text shadow-2xl outline-none">
      {detected && (
        <div className="mb-1 flex items-center gap-2 border-b border-line px-2.5 pt-1 pb-1.5 text-xs text-quiet">
          <span className="shrink-0 font-semibold text-text">{detected.label}</span>
          <span className="min-w-0 truncate font-mono" title={detected.value}>{preview}</span>
        </div>
      )}
      {items.map(item => {
        if (item.kind === 'sep') return <div key={item.id} role="separator" className="my-1 border-t border-line" />;
        const index = actions.indexOf(item), Icon = item.icon;
        return (
          <button key={item.id} type="button" role="menuitem" tabIndex={-1}
            onPointerMove={() => { if (index !== current) setActive(index); }}
            onClick={() => invoke(item)}
            className={`flex min-h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-small transition-colors duration-75 ${index === current ? 'bg-chosen text-text' : 'hover:bg-hover'}`}>
            <Icon aria-hidden className="size-4 shrink-0 text-quiet" strokeWidth={1.75} />
            <span className="min-w-0 flex-1 truncate">{item.text}</span>
            {item.keys && <kbd className={`keycap shrink-0 ${index === current ? 'text-text!' : ''}`}>{item.keys}</kbd>}
          </button>
        );
      })}
    </div>
  );
}
