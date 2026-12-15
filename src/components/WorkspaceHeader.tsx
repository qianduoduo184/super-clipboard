import {Clipboard, Pause, Play, Search, Settings, Layers} from 'lucide-react';

export type Workspace = 'clipboard' | 'files';
export default function WorkspaceHeader({view, recording, status, tone, onViewChange, onRecordingChange, onSettings, onFeatures}: {
  view: Workspace; recording: boolean; status: string; tone: string;
  onViewChange: (view: Workspace) => void; onRecordingChange: () => void; onSettings: () => void;
  onFeatures?: () => void;
}) {
  return <section className="toolbar workspace-header">
    <div className="title-group"><div className="app-mark">{view === 'files' ? <Search size={18} /> : <Clipboard size={18} />}</div><div>
      <h1>{view === 'files' ? '文件搜索' : 'super-clipboard'}</h1>
      <div className={`app-status ${tone}`}><span className="status-dot" aria-hidden="true" /><p role="status" aria-live="polite" title={status}>{status}</p></div>
    </div></div>
    <div className="toolbar-actions">
      <nav className="workspace-tabs" aria-label="工作区切换">
        <button className={view === 'clipboard' ? 'active' : ''} aria-pressed={view === 'clipboard'} onClick={() => onViewChange('clipboard')}><Clipboard size={16} />剪贴板</button>
        <button className={view === 'files' ? 'active' : ''} aria-pressed={view === 'files'} onClick={() => onViewChange('files')}><Search size={16} />文件搜索</button>
      </nav>
      <button className="icon-button" title={recording ? '暂停记录' : '恢复记录'} aria-label={recording ? '暂停记录' : '恢复记录'} onClick={onRecordingChange}>{recording ? <Pause size={17} /> : <Play size={17} />}</button>
      <button className="icon-button" title="设置" aria-label="打开设置" onClick={onSettings}><Settings size={17} /></button>
      {onFeatures && <button className="icon-button" title="效率与隐私" aria-label="打开效率与隐私" onClick={onFeatures}><Layers size={17} /></button>}
    </div>
  </section>;
}
