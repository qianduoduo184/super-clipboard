import {useEffect, useRef, type ReactNode} from 'react';
import {createPortal} from 'react-dom';
import {X} from 'lucide-react';

export default function PreviewDialog({title, onClose, children}: {title: string; onClose: () => void; children: ReactNode}) {
  const dialog = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    dialog.current?.querySelector<HTMLButtonElement>('button')?.focus();
    return () => {if (previous?.isConnected) previous.focus();};
  }, []);
  return createPortal(<div className="preview-dialog-backdrop" onClick={event => {event.stopPropagation(); if (event.target === event.currentTarget) onClose();}}>
    <div className="preview-dialog" ref={dialog} role="dialog" aria-modal="true" aria-label={title} onKeyDown={event => {
      event.stopPropagation();
      if (event.key === 'Escape') {event.preventDefault(); onClose();}
      if (event.key === 'Tab') {
        const controls = Array.from(dialog.current?.querySelectorAll<HTMLElement>('button:not(:disabled), select:not(:disabled), input:not(:disabled), [tabindex="0"]') ?? []);
        const first = controls[0]; const last = controls[controls.length - 1];
        if (event.shiftKey && document.activeElement === first) {event.preventDefault(); last?.focus();}
        else if (!event.shiftKey && document.activeElement === last) {event.preventDefault(); first?.focus();}
      }
    }}>
      <header className="preview-dialog-header"><strong>{title}</strong><button className="icon-button" aria-label="关闭放大预览" onClick={onClose}><X size={18} /></button></header>
      <div className="preview-dialog-content">{children}</div>
    </div>
  </div>, document.body);
}
