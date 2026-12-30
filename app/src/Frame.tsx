import { Minus, Square, X } from 'lucide-react';

/** The buttons of the window. */
export function Frame() {
  const command = (name: 'minimize' | 'toggleMaximize' | 'close') => () => void import('@tauri-apps/api/window').then(({ getCurrentWindow }) => getCurrentWindow()[name]());
  return (
    <div className="flex self-stretch">
      {([['Minimize', Minus, 'minimize'], ['Maximize', Square, 'toggleMaximize'], ['Close', X, 'close']] as const).map(([label, Icon, name]) => (
        <button key={name} type="button" aria-label={label} tabIndex={-1} onClick={command(name)} className="flex w-[46px] items-center justify-center transition-colors duration-100 hover:bg-hover active:bg-chosen"><Icon aria-hidden className={name === 'toggleMaximize' ? 'size-3.5' : 'size-4'} strokeWidth={1.25} /></button>
      ))}
    </div>
  );
}
