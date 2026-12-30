import { useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { Button } from './ui';

/** Also seen while another tab is in front. */
export function Ended({ name, onKeep, onEnd }: { name: string; onKeep: () => void; onEnd: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  return createPortal(
    <dialog ref={dialog} aria-label="Program ended" onClose={onKeep} className="arrive m-auto rounded-xl border border-edge bg-bg p-5 text-text shadow-2xl backdrop:bg-black/55 backdrop:backdrop-blur-[2px]"><p className="max-w-96 font-semibold wrap-anywhere">{name} has ended</p><p className="mt-1">End the session?</p>
      <div className="mt-4 flex justify-end gap-2"><Button autoFocus onClick={() => dialog.current?.close()}>Keep running</Button><Button look="main" onClick={onEnd}>End session</Button></div></dialog>, document.body);
}
