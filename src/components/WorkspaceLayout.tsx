import {useRef, useState, type ButtonHTMLAttributes, type ReactNode} from 'react';
import {Eye, MoreHorizontal, RefreshCw, SlidersHorizontal} from 'lucide-react';
import type {WorkspaceDensity} from '../lib/workspace-model';

export function WorkspaceTypes({label, options, value, onChange, optionProps, children}: {
  label: string; options: {key: string; label: string}[]; value: string;
  onChange: (value: string) => void; optionProps?: (key: string) => ButtonHTMLAttributes<HTMLButtonElement>; children?: ReactNode;
}) {
  const common = options.slice(0, 4), more = options.slice(4);
  return <nav className="workspace-types filter-row" aria-label={label}>
    {common.map(option => <button key={option.key} {...optionProps?.(option.key)} className={`filter-chip ${value === option.key ? 'active' : ''}`} aria-pressed={value === option.key} onClick={() => onChange(option.key)}>{option.label}</button>)}
    {more.length > 0 && <select className={`workspace-more-types ${more.some(option => option.key === value) ? 'active' : ''}`} aria-label="更多类型" value={more.some(option => option.key === value) ? value : ''} onChange={event => {if (event.target.value) onChange(event.target.value);}}>
      <option value="" disabled>更多类型</option>{more.map(option => <option key={option.key} value={option.key}>{option.label}</option>)}
    </select>}
    {children}
  </nav>;
}

export function WorkspaceScope({children, filters, onRefresh, label}: {children: ReactNode; filters: ReactNode; onRefresh: () => void; label: string}) {
  return <section className="workspace-scope" aria-label={label}>
    <div className="workspace-scope-control">{children}</div>
    <details className="workspace-filter-menu" onKeyDown={event => {if (event.key === 'Escape') {event.preventDefault(); event.stopPropagation(); event.currentTarget.open = false; event.currentTarget.querySelector('summary')?.focus();}}}>
      <summary><SlidersHorizontal size={16} />更多筛选</summary><div className="workspace-filter-panel">{filters}</div>
    </details>
    <button className="icon-button workspace-refresh" aria-label={label === '文件搜索范围' ? '刷新文件搜索' : '刷新剪贴板记录'} onClick={onRefresh}><RefreshCw size={16} /></button>
  </section>;
}

export function WorkspaceResultsToolbar({information, sort, density, onDensityChange, preview, onPreviewChange, children, className = ''}: {
  information: ReactNode; sort: ReactNode; density: WorkspaceDensity; onDensityChange: (density: WorkspaceDensity) => void;
  preview: boolean; onPreviewChange: (value: boolean) => void; children?: ReactNode; className?: string;
}) {
  return <header className={`workspace-results-toolbar ${className}`}>
    <span className="workspace-result-information">{information}</span><div className="workspace-result-controls">
      {sort}<select aria-label="列表密度" value={density} onChange={event => onDensityChange(event.target.value as WorkspaceDensity)}><option value="compact">紧凑</option><option value="comfortable">舒适</option></select>
      <button className={`workspace-preview-toggle ${preview ? 'active' : ''}`} aria-label="显示详情预览" aria-pressed={preview} onClick={() => onPreviewChange(!preview)}><Eye size={16} /><span>预览</span></button>{children}
    </div>
  </header>;
}

export function WorkspaceSplitPane({preview, ratio, onRatioChange, label, children, details, className = ''}: {
  preview: boolean; ratio: number; onRatioChange: (ratio: number) => void; label: string; children: ReactNode; details: ReactNode; className?: string;
}) {
  const grid = useRef<HTMLElement>(null);
  const [dragging, setDragging] = useState(false);
  const clamp = (value: number) => Math.max(.25, Math.min(.75, value));
  return <section ref={grid} className={`workspace-split ${className} ${preview ? '' : 'no-preview'}`} style={{gridTemplateColumns: preview ? `minmax(0, ${1 - ratio}fr) 6px minmax(0, ${ratio}fr)` : 'minmax(0, 1fr)'}}>
    {children}{preview && <><div className={`resize-handle workspace-divider ${dragging ? 'resizing' : ''}`} role="separator" aria-label={label} aria-orientation="vertical" aria-valuemin={25} aria-valuemax={75} aria-valuenow={Math.round(ratio * 100)} tabIndex={0}
      onPointerDown={event => {if (event.button !== 0) return; event.preventDefault(); event.currentTarget.setPointerCapture(event.pointerId); setDragging(true);}}
      onPointerMove={event => {if (!event.currentTarget.hasPointerCapture(event.pointerId) || !grid.current) return; const rect = grid.current.getBoundingClientRect(); onRatioChange(clamp((rect.right - event.clientX) / Math.max(1, rect.width - 6)));}}
      onPointerUp={event => {if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId); setDragging(false);}}
      onLostPointerCapture={() => setDragging(false)} onPointerCancel={() => setDragging(false)}
      onKeyDown={event => {if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return; event.preventDefault(); event.stopPropagation(); onRatioChange(event.key === 'Home' ? .25 : event.key === 'End' ? .75 : clamp(ratio + (event.key === 'ArrowLeft' ? .05 : -.05)));}} />{details}</>}
  </section>;
}

export function WorkspaceRowContent({icon, title, metadata, trailing, management}: {icon: ReactNode; title: ReactNode; metadata: ReactNode; trailing?: ReactNode; management?: ReactNode}) {
  return <>{management && <span className="workspace-row-management">{management}</span>}<span className="workspace-row-icon">{icon}</span><span className="workspace-row-description"><span className="workspace-row-title">{title}</span><span className="workspace-row-meta">{metadata}</span></span><span className="workspace-row-trailing">{trailing}</span></>;
}

export function WorkspaceDetails({title, type, metadata, information, children, actions, className = ''}: {title: ReactNode; type: string; metadata: ReactNode; information: ReactNode; children: ReactNode; actions: ReactNode; className?: string}) {
  return <aside className={`workspace-details ${className}`}><div className="workspace-details-summary"><header className="workspace-details-header"><h2>{title}</h2><span className="detail-type">{type}</span></header><div className="workspace-details-meta">{metadata}</div>{information}</div><div className="workspace-details-body">{children}</div>{actions}</aside>;
}

export function WorkspaceActionBar({primary, copy, more, className = ''}: {primary: ReactNode; copy: ReactNode; more: ReactNode; className?: string}) {
  return <footer className={`workspace-action-bar ${className}`}>{primary}{copy}<details className="workspace-action-menu" onKeyDown={event => {if (event.key === 'Escape') {event.stopPropagation(); event.currentTarget.open = false; event.currentTarget.querySelector('summary')?.focus();}}}><summary aria-label="更多操作"><MoreHorizontal size={16} /></summary><div className="workspace-action-options" onClick={event => {const button = (event.target as HTMLElement).closest('button'); if (button) {const parent = event.currentTarget.closest('details'); if (parent) parent.open = false;}}}>{more}</div></details></footer>;
}

export function WorkspaceStatusBar({message, progress}: {message: ReactNode; progress?: ReactNode}) {
  return <footer className="workspace-status-bar"><span className="workspace-status-message" role="status" aria-live="polite">{message}</span><div className="workspace-status-progress">{progress}</div></footer>;
}

export function WorkspaceState({title, children, error = false}: {title: string; children?: ReactNode; error?: boolean}) {
  return <div className={`workspace-state empty-state ${error ? 'is-error' : ''}`} role={error ? 'alert' : 'status'}><strong>{title}</strong>{children}</div>;
}
