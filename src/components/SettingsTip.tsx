import {useEffect, useId, useLayoutEffect, useRef, useState} from 'react';
import {createPortal} from 'react-dom';
import {Info} from 'lucide-react';

export default function SettingsTip({label, text}: {label: string; text: string}) {
  const id = useId();
  const trigger = useRef<HTMLSpanElement>(null);
  const tooltip = useRef<HTMLDivElement>(null);
  const hovered = useRef(false);
  const focused = useRef(false);
  const closeTimer = useRef<ReturnType<typeof setTimeout>>();
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState({left: 0, top: 0});
  function show() {
    clearTimeout(closeTimer.current);
    setOpen(true);
  }
  function hideWhenIdle() {
    clearTimeout(closeTimer.current);
    closeTimer.current = setTimeout(() => {
      if (!hovered.current && !focused.current) setOpen(false);
    }, 100);
  }
  function dismiss() {
    clearTimeout(closeTimer.current);
    hovered.current = false;
    setOpen(false);
  }
  useEffect(() => () => clearTimeout(closeTimer.current), []);
  useLayoutEffect(() => {
    if (!open || !trigger.current || !tooltip.current) return;
    const anchor = trigger.current.getBoundingClientRect();
    const bubble = tooltip.current.getBoundingClientRect();
    const left = Math.max(12, Math.min(anchor.left, window.innerWidth - bubble.width - 12));
    const below = anchor.bottom + 8;
    const top = Math.max(12, Math.min(below + bubble.height <= window.innerHeight - 12 ? below : anchor.top - bubble.height - 8, window.innerHeight - bubble.height - 12));
    setPosition({left, top});
  }, [open, text]);
  useEffect(() => {
    if (!open) return;
    const close = () => dismiss();
    const escape = (event: KeyboardEvent) => {if (event.key === 'Escape') {event.preventDefault(); event.stopPropagation(); dismiss();}};
    document.addEventListener('keydown', escape, true);
    window.addEventListener('resize', close);
    window.addEventListener('scroll', close, true);
    return () => {
      document.removeEventListener('keydown', escape, true);
      window.removeEventListener('resize', close);
      window.removeEventListener('scroll', close, true);
    };
  }, [open]);
  return <span className="settings-tip">
    <span ref={trigger} className="settings-tip-trigger" role="button" tabIndex={0} aria-label={`${label}说明`} aria-describedby={open ? id : undefined}
      onMouseEnter={() => {hovered.current = true; show();}}
      onMouseLeave={() => {hovered.current = false; hideWhenIdle();}}
      onFocus={() => {focused.current = true; show();}}
      onBlur={() => {focused.current = false; hideWhenIdle();}}
      onClick={event => {event.preventDefault(); event.stopPropagation(); show();}}
      onKeyDown={event => {
        if (event.key === 'Escape' && open) {event.preventDefault(); event.stopPropagation(); dismiss();}
        if (event.key === 'Enter' || event.key === ' ') {event.preventDefault(); event.stopPropagation(); show();}
      }}><Info size={14} aria-hidden="true" /></span>
    {open && createPortal(<div id={id} ref={tooltip} role="tooltip" className="settings-tip-content" style={position}
      onMouseEnter={() => {hovered.current = true; show();}}
      onMouseLeave={() => {hovered.current = false; hideWhenIdle();}}>{text}</div>, document.body)}
  </span>;
}
