import {useEffect, useRef} from 'react';
import {Search, X} from 'lucide-react';

export default function WorkspaceSearch({value, onChange, label, placeholder, clearLabel, focusRequest = 0}: {value: string; onChange: (value: string) => void; label: string; placeholder: string; clearLabel: string; focusRequest?: number}) {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {input.current?.focus();}, [focusRequest]);
  return <section className="search-row workspace-search"><Search size={18} />
    <input ref={input} value={value} onChange={event => onChange(event.target.value)} aria-label={label} placeholder={placeholder} autoFocus />
    {value && <button className="search-clear-button" aria-label={clearLabel} title={clearLabel} onClick={() => {onChange(''); input.current?.focus();}}><X size={15} /></button>}
  </section>;
}
