import { ExternalLink, FolderOpen } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { api } from './api';
import { arriving, refreshArriving, share } from './arrival';
import { remember, useStore } from './store';
import { open } from './tabs';
import type { Making } from './types/Making';
import type { Part } from './types/Part';
import type { Sandboxes } from './types/Sandboxes';
import { Button, Check, Choice } from './ui';
import { size } from './words';

const states: Record<Part, string> = { on: 'On', off: 'Off', restart: 'Waits for a restart of Windows', missing: 'Not in this Windows' };

/** What there is to run files in, looked at again whenever something ends. */
export function useSandboxes(onError: (problem: unknown) => void): { there: Sandboxes | null; look: () => void } {
  const [there, setThere] = useState<Sandboxes | null>(null);
  const { step } = useStore(arriving);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const look = useCallback((): void => { api.sandboxes().then(setThere, onError); }, []);
  useEffect(look, [look, step]);
  return { there, look };
}

/** Whether Windows can do it, and a way to change that. */
export function HyperV({ there, look, onError }: { there: Sandboxes; look: () => void; onError: (problem: unknown) => void }) {
  const [isTurning, setTurning] = useState(false);
  const isOff = there.hyperV === 'off';
  useEffect(() => {
    if (!isTurning || !isOff) return;
    const timer = setInterval(look, 3000), end = setTimeout(() => setTurning(false), 600_000);
    return () => { clearInterval(timer); clearTimeout(end); };
  }, [isTurning, isOff, look]);
  return (
    <span className="flex flex-wrap items-center gap-3"><span className={there.hyperV === 'on' ? 'text-quiet' : 'text-warn'}>{isTurning && isOff ? 'Turning on…' : states[there.hyperV]}</span>
      {isOff && !isTurning && <Button onClick={() => { setTurning(true); api.turn_on_hyper_v().catch(problem => { setTurning(false); onError(problem); }); }}>Turn on</Button>}
      {there.hyperV === 'on' && there.needsAdministrator && <Button onClick={() => void api.restart_as_administrator().catch(onError)}>Restart as administrator</Button>}</span>
  );
}

export interface WindowsForm { from: 'normal' | 'load' | 'own'; image: string; folder: string; agreed: boolean; change: (part: Partial<Pick<WindowsForm, 'from' | 'image' | 'folder' | 'agreed'>>) => void; isReady: boolean; start: () => Promise<void> }
export function useWindows(onError: (problem: unknown) => void): WindowsForm {
  const [form, setForm] = useState({ from: 'normal' as 'normal' | 'load' | 'own', image: '', folder: '', agreed: false });
  useEffect(() => { api.suggest_folder().then(folder => setForm(now => ({ ...now, folder: now.folder || folder })), onError); }, []);
  return {
    ...form, change: part => setForm(now => ({ ...now, ...part })), isReady: form.agreed && Boolean(form.folder) && (form.from !== 'own' || Boolean(form.image)),
    start: async () => {
      await api.set_up({ image: form.from === 'own' ? form.image : null, folder: form.folder, agreed: form.agreed, mode: form.from });
      remember('sandboxWaits', true);
      await refreshArriving();
      if (form.from === 'load' || form.from === 'normal') open({ kind: 'download' }, true);
    },
  };
}

/** Step-by-step instructions for downloading the regular Windows 11 ISO from Microsoft. */
function NormalSteps() {
  return (
    <ol className="list-decimal space-y-1 pl-5 text-small text-quiet">
      <li>Under <strong className="font-medium text-text">Download Windows 11 Disk Image (ISO)</strong>, pick <strong className="font-medium text-text">Windows 11 (multi-edition ISO for x64 devices)</strong> and click <strong className="font-medium text-text">Download Now</strong>.</li>
      <li>Choose your language and click <strong className="font-medium text-text">Confirm</strong>.</li>
      <li>Click <strong className="font-medium text-text">64-bit Download</strong> and save it to <strong className="font-medium text-text">Downloads</strong>.</li>
    </ol>
  );
}

/** Which Windows, and where it goes. */
export function WindowsFields({ form, onError }: { form: WindowsForm; onError: (problem: unknown) => void }) {
  return (
    <div className="space-y-3">
      <Line text="Windows"><Choice label="Windows" value={form.from} onChange={from => form.change({ from })} options={[{ value: 'normal', text: 'Normal (Recommended)' }, { value: 'load', text: 'Evaluation' }, { value: 'own', text: 'Own image' }]} /></Line>
      {form.from === 'normal' && <div className="space-y-2 rounded-lg border border-line bg-surface/60 p-3.5">
        <p className="text-small text-quiet">No expiry. Opens Microsoft’s download page in your browser — <span className="text-text">will auto detect when download completes</span>.</p>
        <NormalSteps />
      </div>}
      {form.from === 'load' && <Line text=""><span className="text-quiet">Windows 11 Enterprise, 8.2 GB, expires after 90 days. Downloads automatically.</span></Line>}
      {form.from === 'own' && <Pick label="Windows image" value={form.image} onChange={image => form.change({ image })} pick={() => api.pick_image()} onError={onError} />}
      <Pick label="Folder" value={form.folder} onChange={folder => form.change({ folder })} pick={() => api.pick_folder()} onError={onError} />
      <Line text=""><label className="flex items-center gap-3"><Check label="I accept Microsoft's licence terms" checked={form.agreed} onChange={agreed => form.change({ agreed })} />I accept Microsoft’s licence terms</label>
        <button type="button" onClick={() => void api.show_terms().catch(onError)} className="cursor-pointer underline decoration-edge underline-offset-2 hover:decoration-accent">Read them</button></Line>
      <Line text=""><span className="text-quiet">Needs {form.from === 'load' ? 49 : 40} GB</span></Line>
    </div>
  );
}

/** How far it is, and what can be done about it. */
export function Arrives({ there, onError }: { there: Sandboxes | null; onError: (problem: unknown) => void }) {
  const now = useStore(arriving), [making, setMaking] = useState<Making | null>(null), isMaking = now.step === 'making';
  const [isSure, setIsSure] = useState(false);
  useEffect(() => {
    if (!isMaking) return;
    const look = (): void => void api.making().then(setMaking, () => {});
    look();
    const timer = setInterval(look, 1000);
    return () => clearInterval(timer);
  }, [isMaking]);
  const act = (work: Promise<void>): void => { setIsSure(false); work.catch(onError).finally(() => void refreshArriving()); };
  const pickSaved = (): void => { void api.pick_image().then(image => { if (image) act(api.use_downloaded_image({ image })); }, onError); };
  if (now.step === 'none') return null;
  const cancel = isSure ? <><Button autoFocus onClick={() => act(api.cancel_setup())}>Delete what is here</Button><Button look="quiet" onClick={() => setIsSure(false)}>Keep</Button></> : <Button look="quiet" onClick={() => now.done > 0 && now.step !== 'waiting' ? setIsSure(true) : act(api.cancel_setup())}>Cancel</Button>;
  return (
    <div role="group" aria-label="Windows for the sandbox" className="card max-w-2xl space-y-3">
      {now.step === 'waiting' && <>
        <div className="num flex items-center justify-between gap-4"><span className="flex items-center gap-2 font-semibold"><span aria-hidden className="pulse size-2 rounded-full bg-accent" />{now.done > 0 ? 'Downloading in browser' : 'Waiting for Windows download'}</span><span className="text-quiet">{now.done > 0 ? `${size(now.done)}${now.speed > 0 ? `, ${size(now.speed)}/s` : ''}` : 'Watching Downloads'}</span></div>
        <div className="h-1.5 overflow-hidden rounded-full bg-line"><div className="sweep h-full w-1/4 rounded-full bg-accent" /></div>
        <p className="text-small text-text">Will auto detect when download completes.</p>
        <NormalSteps />
        <div className="flex flex-wrap gap-2"><Button look="main" icon={ExternalLink} onClick={() => void api.open_windows_download().catch(onError)}>Open download page</Button><Button icon={FolderOpen} onClick={pickSaved}>Choose file…</Button>{cancel}</div></>}
      {(now.step === 'loading' || now.step === 'paused') && <>
        <div className="num flex items-center justify-between gap-4"><span className="font-semibold">{now.step === 'paused' ? 'Paused' : `Downloading Windows ${share(now)}%`}</span><span className="text-quiet">{now.all > 0 ? `${size(now.done)} of ${size(now.all)}` : ''}{now.speed > 0 && `, ${size(now.speed)}/s`}</span></div>
        <div role="progressbar" aria-label="Windows" aria-valuenow={share(now)} aria-valuemin={0} aria-valuemax={100} className="h-1.5 overflow-hidden rounded-full bg-line"><div className="h-full bg-accent transition-[width] duration-500" style={{ width: `${share(now)}%` }} /></div>
        <div className="flex gap-2">{now.step === 'paused' ? <Button look="main" onClick={() => act(api.go_on_with_setup())}>Go on</Button> : <Button onClick={() => act(api.pause_setup())}>Pause</Button>}{cancel}</div></>}
      {now.step === 'ready' && <><p className="font-semibold">Windows is here</p>
        <div className="flex flex-wrap items-center gap-2">{there?.hyperV === 'on' ? there.needsAdministrator ? <><span className="text-quiet">Making the machine needs administrator rights.</span><Button look="main" onClick={() => void api.restart_as_administrator().catch(onError)}>Restart as administrator</Button></> : <Button look="main" onClick={() => act(api.go_on_with_setup())}>Make the machine</Button> : <span className="text-quiet">Hyper-V has to be on first.</span>}{cancel}</div></>}
      {isMaking && <p role="status" className="flex items-center gap-2"><span aria-hidden className="pulse size-2 rounded-full bg-accent" />{making?.step || 'Making the machine'}…</p>}
      {now.step === 'failed' && <><p role="alert" className="text-warn">{now.error}</p><div className="flex gap-2"><Button look="main" onClick={() => act(api.go_on_with_setup())}>Try again</Button>{cancel}</div></>}
    </div>
  );
}

export const Line = ({ text, children }: { text: string; children: React.ReactNode }) => <div className="flex flex-wrap items-center gap-x-3 gap-y-1"><span className="w-28 shrink-0 text-quiet">{text}</span>{children}</div>;

export const Pick = ({ label, value, onChange, pick, onError }: { label: string; value: string; onChange: (value: string) => void; pick: () => Promise<string | null>; onError: (problem: unknown) => void }) => (
  <Line text={label}><input type="text" aria-label={label} value={value} spellCheck={false} onChange={event => onChange(event.target.value)} className="h-8 w-96 max-w-full min-w-0 rounded-md border border-edge bg-bg px-3 font-mono text-small" />
    <Button aria-label={`Choose ${label.toLowerCase()}`} onClick={() => void pick().then(found => { if (found) onChange(found); }, onError)}>Choose…</Button></Line>
);
