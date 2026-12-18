import {lazy, Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent} from 'react';
import {convertFileSrc, isTauri} from '@tauri-apps/api/core';
import {Copy, ExternalLink, Eye, FolderOpen, Search} from 'lucide-react';
import {FILE_CATEGORIES, currentFileResponse, defaultFileSearchSettings, filePageOffset, fileRowHeight, fileSize, rememberDirectory} from '../../lib/file-search-model';
import {getErrorMessage} from '../../lib/settings-model';
import {calculateVirtualWindow} from '../../lib/history-ui';
import {cancelFileSearch, copyFileSearchPath, getFilePreview, getFileSearchDetail, getFileSearchStatus, getSettings, openFileSearchResult, openEverythingDownload, searchFiles, selectDirectory, selectEverythingExecutable, startFileSearchEngine, updateFileSearchSettings} from './api';
import type {EngineStatus, FileCategory, FilePreview, FileResult, FileSearchPage, FileSearchSettings, FileSort} from './types';
const PdfPreview = lazy(() => import('./PdfPreview'));
import ImagePreview from '../../components/ImagePreview';
import TextPreview from '../../components/TextPreview';
import {hideMainWindow} from '../../lib/main-window';
import WorkspaceHeader from '../../components/WorkspaceHeader';
import WorkspaceSearch from '../../components/WorkspaceSearch';
import FileIcon from './FileIcon';
import {WorkspaceTypes, WorkspaceScope, WorkspaceResultsToolbar, WorkspaceSplitPane, WorkspaceRowContent, WorkspaceDetails, WorkspaceActionBar, WorkspaceStatusBar, WorkspaceState} from '../../components/WorkspaceLayout';

let requestSerial = 0;
const SORTS: {key: FileSort; label: string}[] = [
  {key: 'modified_desc', label: '修改时间：最新优先'}, {key: 'modified_asc', label: '修改时间：最早优先'},
  {key: 'name_asc', label: '名称：升序'}, {key: 'name_desc', label: '名称：降序'},
  {key: 'path_asc', label: '路径：升序'}, {key: 'size_desc', label: '大小：最大优先'},
];
function date(value: number | null) {return value == null ? '未知' : new Date(value).toLocaleString();}

export type FileSearchSession = {
  query: string; rootPath: string | null; category: FileCategory;
  options: FileSearchSettings; engine: EngineStatus | null; offset: number;
  page: FileSearchPage | null; selected: FileResult | null; message: string;
  cache: Map<string, {page: FileSearchPage; time: number}>;
  lastApplied: {key: string; time: number} | null;
  scrollTop: number; previewRatio: number;
};

function PreviewPane({file, enabled, windowVisible, report}: {file: FileResult | null; enabled: boolean; windowVisible: boolean; report: (message: string) => void}) {
  const [detail, setDetail] = useState<FileResult | null>(null);
  const [preview, setPreview] = useState<FilePreview | null>(null);
  const [sheet, setSheet] = useState<string | null>(null);
  const [slide, setSlide] = useState(0);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);
  useEffect(() => {
    if (!windowVisible) return;
    let ignore = false; setDetail(file); setSheet(null); setSlide(0); setPreview(null); setError('');
    if (file) void getFileSearchDetail(file.token).then(value => {if (!ignore) setDetail(value);}).catch(e => {if (!ignore) setError(getErrorMessage(e, '文件无法访问'));});
    return () => {ignore = true;};
  }, [file?.token, windowVisible]);
  useEffect(() => {
    let ignore = false;
    if (!windowVisible) {setLoading(false); return;}
    if (!file || !enabled) {setPreview(null); setLoading(false); return;}
    const id = ++requestSerial; setPreview(null); setLoading(true); setError('');
    void getFilePreview({token: file.token, requestId: id, sheet, slide}).then(value => {
      if (!ignore && currentFileResponse(id, value)) setPreview(value);
    }).catch(e => {if (!ignore && !String(e).includes('PREVIEW_SUPERSEDED')) setError(getErrorMessage(e, '文件无法预览'));})
      .finally(() => {if (!ignore) setLoading(false);});
    return () => {ignore = true;};
  }, [file?.token, enabled, sheet, slide, windowVisible]);
  useEffect(() => {
    if (windowVisible) return;
    const timer = window.setTimeout(() => setPreview(null), 30000);
    return () => window.clearTimeout(timer);
  }, [windowVisible]);
  if (!file) return <aside className="workspace-details file-detail"><WorkspaceState title="选择文件"><p>选择文件查看信息与预览</p></WorkspaceState></aside>;
  const info = detail ?? file;
  const mediaUrl = preview?.mediaToken ? convertFileSrc(preview.mediaToken, 'file-preview') : null;
  async function open(operation: 'open' | 'reveal') {try {await openFileSearchResult(file!.token, operation);} catch(e) {report(getErrorMessage(e, '文件操作失败'));}}
  return <WorkspaceDetails className="file-detail" title={<span className="file-detail-header"><FileIcon file={info} /><span>{info.name}</span></span>} type={info.isDirectory ? '文件夹' : info.extension?.toUpperCase() || '文件'} metadata={
    <span className="file-summary-meta">{info.isDirectory ? '文件夹' : fileSize(info.size)} · {date(info.modifiedAt)}</span>
  } information={<details className="workspace-information file-information"><summary>详细信息与完整路径</summary><dl className="file-metadata"><dt>类型</dt><dd>{info.isDirectory ? '文件夹' : info.extension?.toUpperCase() || '文件'}</dd><dt>大小</dt><dd>{info.isDirectory ? '—' : fileSize(info.size)}</dd><dt>修改时间</dt><dd>{date(info.modifiedAt)}</dd><dt>创建时间</dt><dd>{date(info.createdAt)}</dd><dt>完整路径</dt><dd title={info.fullPath}>{info.fullPath}</dd></dl></details>} actions={
    <WorkspaceActionBar className="file-detail-actions" primary={<button className="primary-action" onClick={() => void open('open')}><ExternalLink size={16} />打开</button>} copy={<button title="复制完整路径" onClick={() => void copyFileSearchPath(file.token).then(() => report('完整路径已复制')).catch(e => report(getErrorMessage(e, '复制失败')))}><Copy size={16} />复制路径</button>} more={<button onClick={() => void open('reveal')}><FolderOpen size={16} />定位所在目录</button>} />
  }>
    <div className="file-preview-body">
      {windowVisible && <>
      {!enabled && <p className="file-hint">文件预览已关闭</p>}
      {loading && <p role="status" className="file-hint">正在读取内容…</p>}
      {error && <p role="alert" className="file-error">{error}</p>}
      {preview?.message && <p className="file-hint">{preview.message}</p>}
      {preview?.truncated && <p className="file-hint">内容较大，当前显示有限预览。</p>}
      {preview?.kind === 'text' && <TextPreview key={file.token} content={preview.text || '文件没有可显示的正文'} />}
      {preview?.kind === 'image' && mediaUrl && <ImagePreview url={mediaUrl} title={info.name} />}
      {preview?.kind === 'pdf' && mediaUrl && <Suspense fallback={<p className="file-hint">正在加载 PDF 预览…</p>}><PdfPreview url={mediaUrl} /></Suspense>}
      {preview?.kind === 'slides' && <><div className="file-preview-controls"><button disabled={slide === 0} onClick={() => setSlide(s => s - 1)}>上一张</button><span>{preview.slide + 1} / {preview.slideCount}</span><button disabled={slide + 1 >= preview.slideCount} onClick={() => setSlide(s => s + 1)}>下一张</button></div><TextPreview key={`${file.token}-${slide}`} content={preview.text || '此幻灯片没有可显示的文字'} /></>}
      {preview?.kind === 'table' && <>
        {preview.sheets.length > 0 && <select className="file-sheet-select" aria-label="工作表" value={sheet ?? preview.sheet ?? ''} onChange={e => setSheet(e.target.value)}>{preview.sheets.map(name => <option key={name}>{name}</option>)}</select>}
        <div className="file-table-wrap"><table className="file-table"><tbody>{preview.rows.map((row, index) => <tr key={index}><th>{index + 1}</th>{row.map((cell, column) => <td key={column} title={cell}>{cell}</td>)}</tr>)}</tbody></table>{preview.rows.length === 0 && <p className="file-hint">工作表没有可显示的数据</p>}</div>
      </>}
      {preview?.kind === 'archive' && <ul className="file-archive-list">{preview.entries.map((entry, index) => <li key={index}><span>{entry.isDirectory ? '📁 ' : ''}{entry.name}</span><small>{entry.isDirectory ? '—' : fileSize(entry.size)}</small></li>)}</ul>}
      </>}
    </div>
  </WorkspaceDetails>;
}
export default function FileSearchView({onBack, onSettings, recording, onRecordingChange, focusRequest, onFeatures, windowVisible, session}: {onBack: () => void; onSettings: () => void; recording: boolean; onRecordingChange: () => void; focusRequest: number; onFeatures?:()=>void; windowVisible: boolean; session: {current: FileSearchSession | null}}) {
  const restored = useRef(session.current).current;
  const fresh = useRef(!!restored && restored.engine?.state === 'ready' && !!restored.lastApplied && Date.now() - restored.lastApplied.time < 60000).current;
  const [query, setQuery] = useState(restored?.query ?? ''); const [debounced, setDebounced] = useState(restored?.query ?? '');
  const [searchTick, setSearchTick] = useState(0);
  const queryChanged = useRef(false);
  const [rootPath, setRootPath] = useState<string | null>(restored?.rootPath ?? null); const [category, setCategory] = useState<FileCategory>(restored?.category ?? 'all');
  const [options, setOptions] = useState<FileSearchSettings>(restored?.options ?? defaultFileSearchSettings);
  const [engine, setEngine] = useState<EngineStatus | null>(fresh ? restored!.engine : null); const [initialized, setInitialized] = useState(fresh);
  const [offset, setOffset] = useState(restored?.offset ?? 0); const [page, setPage] = useState<FileSearchPage | null>(fresh ? restored!.page : null);
  const [selected, setSelected] = useState<FileResult | null>(fresh ? restored!.selected : null); const [loading, setLoading] = useState(false);
  const [message, setMessage] = useState(fresh ? restored!.message : '正在连接本机文件搜索'); const [revision, setRevision] = useState(0);
  const [jump, setJump] = useState(String(Math.floor((restored?.offset ?? 0) / 50) + 1)); const [starting, setStarting] = useState(false);
  const [menu, setMenu] = useState<{x: number; y: number; file: FileResult} | null>(null);
  const [scrollTop, setScrollTop] = useState(restored?.scrollTop ?? 0); const [viewportHeight, setViewportHeight] = useState(380);
  const alive = useRef(true); const expected = useRef(0); const optionsRef = useRef(options);
  const pendingRequest = useRef<number | null>(null);
  function cancelPendingSearch() {
    const requestId = pendingRequest.current; pendingRequest.current = null;
    if (requestId !== null) void cancelFileSearch(requestId).catch(() => {});
  }
  const cache = useRef(fresh ? restored!.cache : new Map<string, {page: FileSearchPage; time: number}>());
  const lastApplied = useRef<{key: string; time: number} | null>(fresh ? restored!.lastApplied : null);
  useEffect(() => {
    if (windowVisible) return;
    expected.current = ++requestSerial;
    cancelPendingSearch();
    const timer = window.setTimeout(() => cache.current.clear(), 30000);
    return () => window.clearTimeout(timer);
  }, [windowVisible]);
  const saving = useRef(Promise.resolve()); const list = useRef<HTMLDivElement>(null);
  const [previewRatio, setPreviewRatio] = useState(restored?.previewRatio ?? 0.47);
  useLayoutEffect(() => {if (list.current) list.current.scrollTop = scrollTop;}, [engine?.state]);
  useEffect(() => {
    session.current = {query, rootPath, category, options, engine, offset, page, selected, message, cache: cache.current, lastApplied: lastApplied.current, scrollTop, previewRatio};
  }, [query, rootPath, category, options, engine, offset, page, selected, message, scrollTop, previewRatio, session]);
  const rowHeight = fileRowHeight(options.compact_results);
  const virtual = useMemo(() => calculateVirtualWindow({itemCount: page?.items.length ?? 0, scrollTop, itemHeight: rowHeight, viewportHeight, overscan: 2}), [page?.items.length, scrollTop, viewportHeight, rowHeight]);
  useEffect(() => {
    if (!list.current) return;
    const target = list.current; const observer = new ResizeObserver(() => setViewportHeight(target.clientHeight));
    observer.observe(target); return () => observer.disconnect();
  }, [engine?.state]);
  const save = (next: FileSearchSettings) => {
    optionsRef.current = next; setOptions(next);
    saving.current = saving.current.catch(() => {}).then(async () => {await updateFileSearchSettings(next);}).catch(e => {if (alive.current) setMessage(getErrorMessage(e, '文件搜索设置保存失败'));});
  };
  useEffect(() => {
    alive.current = true;
    if (!isTauri()) {setMessage('文件搜索需要 Windows 桌面版，请运行完整应用。'); return () => {alive.current = false;};}
    if (!fresh) void (async () => {
      try {
        const [settings, status] = await Promise.all([getSettings(), getFileSearchStatus()]);
        if (!alive.current) return;
        const next = {...defaultFileSearchSettings(), ...settings.file_search};
        if (next.sort === 'modified_desc' && !status.fastSorts.includes('modified_desc')) next.sort = 'name_asc';
        optionsRef.current = next; setOptions(next); setEngine(status); setMessage(status.message); setInitialized(true);
      } catch(e) {if (alive.current) setMessage(getErrorMessage(e, '文件搜索需要 Windows 完整应用后端，请运行 npm run tauri dev'));}
    })();
    return () => {alive.current = false; expected.current = ++requestSerial; cancelPendingSearch();};
  }, []);
  useEffect(() => {
    if (!queryChanged.current) return;
    const timer = window.setTimeout(() => {queryChanged.current = false; setDebounced(query); setSearchTick(t => t + 1);}, 120);
    return () => window.clearTimeout(timer);
  }, [query]);
  async function refreshEngine() {
    try {const status = await getFileSearchStatus(); if (!alive.current) return; setEngine(status); setMessage(status.message); if (status.state === 'ready') {setInitialized(true); setStarting(false);}}
    catch(e) {if (alive.current) setMessage(getErrorMessage(e, '连接失败'));}
  }
  useEffect(() => {
    if (!windowVisible || (!starting && engine?.state !== 'loading')) return;
    const timer = window.setInterval(() => void refreshEngine(), 2000); const stop = window.setTimeout(() => {setStarting(false); window.clearInterval(timer);}, 30000);
    return () => {window.clearInterval(timer); window.clearTimeout(stop);};
  }, [starting, engine?.state, windowVisible]);
  useEffect(() => {
    if (!windowVisible || !initialized || engine?.state !== 'ready') {setLoading(false); return;}
    const key = JSON.stringify([debounced, rootPath, category, options.sort, offset, revision]);
    const preserve = lastApplied.current?.key === key;
    if (preserve && page && Date.now() - lastApplied.current!.time < 300000) return;
    let ignore = false; const id = ++requestSerial; expected.current = id;
    setLoading(true); if (!preserve) {setPage(null); setSelected(null);} setMenu(null); setMessage('正在搜索…');
    const existing = cache.current.get(key);
    const apply = (value: FileSearchPage) => {
      if (ignore || !currentFileResponse(expected.current, value)) return;
      lastApplied.current = {key, time: Date.now()};
      setPage(value); setSelected((preserve && value.items.find(item => item.fullPath === selected?.fullPath)) || value.items[0] || null); setLoading(false); setJump(String(Math.floor(offset / 50) + 1));
      setMessage(value.total ? `${value.elapsedMs} ms · Everything 索引搜索` : '没有符合条件的文件');
      if (!preserve) {if (list.current) list.current.scrollTop = 0; setScrollTop(0);}
    };
    if (existing && Date.now() - existing.time < 60000) apply({...existing.page, requestId: id});
    else {
      pendingRequest.current = id;
      void searchFiles({requestId: id, query: debounced, rootPath, category, sort: options.sort, offset, limit: 50}).then(value => {
      if (ignore || !currentFileResponse(expected.current, value)) return;
      cache.current.set(key, {page: value, time: Date.now()}); while (cache.current.size > 5) cache.current.delete(cache.current.keys().next().value!);
      apply(value);
    }).catch(e => {if (!ignore && expected.current === id) {setLoading(false); setMessage(String(e).includes('SEARCH_SUPERSEDED') ? '搜索已取消，请刷新重试' : getErrorMessage(e, '搜索失败'));}})
      .finally(() => {if (pendingRequest.current === id) pendingRequest.current = null;});
    }
    return () => {ignore = true; if (pendingRequest.current === id) cancelPendingSearch();};
  }, [initialized, engine?.state, debounced, searchTick, rootPath, category, options.sort, offset, revision, windowVisible]);
  function changeQuery(value: string) {if (value === query) return; queryChanged.current = true; expected.current = ++requestSerial; setQuery(value); setOffset(0); setPage(null); setSelected(null); cancelPendingSearch();}
  function changeRoot(value: string | null) {setRootPath(value); setOffset(0); if (value) save({...optionsRef.current, recent_dirs: rememberDirectory(optionsRef.current.recent_dirs, value)});}
  async function chooseRoot() {try {const value = await selectDirectory(); if (value && alive.current) changeRoot(value);} catch(e) {setMessage(getErrorMessage(e, '目录选择失败'));}}
  async function chooseEngine() {try {const value = await selectEverythingExecutable(); if (!value) return; const next = {...optionsRef.current, everything_path: value}; await updateFileSearchSettings(next); if (alive.current) {optionsRef.current = next; setOptions(next); await refreshEngine();}} catch(e) {setMessage(getErrorMessage(e, 'Everything 路径无效'));}}
  async function startEngine() {try {setStarting(true); setMessage('正在启动 Everything…'); await startFileSearchEngine(); await refreshEngine();} catch(e) {setStarting(false); setMessage(getErrorMessage(e, '启动失败'));}}
  async function operate(file: FileResult, operation: 'open' | 'reveal' | 'copy') {setMenu(null); try {if (operation === 'copy') {await copyFileSearchPath(file.token); setMessage('完整路径已复制');} else await openFileSearchResult(file.token, operation);} catch(e) {setMessage(getErrorMessage(e, '文件操作失败'));}}
  function keyboard(event: KeyboardEvent<HTMLElement>) {
    if (event.key === 'Escape') {event.preventDefault(); const openMenu = event.currentTarget.querySelector<HTMLDetailsElement>('.workspace-filter-menu[open], .workspace-action-menu[open]'); if (openMenu) {openMenu.open = false; openMenu.querySelector('summary')?.focus();} else if (menu) setMenu(null); else if (query) changeQuery(''); else if (isTauri()) void hideMainWindow().catch(() => {}); return;}
    const tag = (event.target as HTMLElement).tagName;
    if ((event.target as HTMLElement).closest('details, [role="separator"]')) return;
    if (tag === 'BUTTON' && !(event.target as HTMLElement).classList.contains('file-result')) return;
    if (tag === 'INPUT' && (event.target as HTMLInputElement).type === 'checkbox') return;
    if (tag === 'SELECT' || (tag === 'INPUT' && (event.target as HTMLInputElement).type === 'number')) return;
    if (event.key === 'Enter' && selected) {event.preventDefault(); void operate(selected, 'open');}
    if ((event.key === 'ArrowDown' || event.key === 'ArrowUp') && page?.items.length) {
      event.preventDefault(); const index = page.items.findIndex(f => f.token === selected?.token); const next = Math.max(0, Math.min(page.items.length - 1, index + (event.key === 'ArrowDown' ? 1 : -1)));
      setSelected(page.items[next]); if (list.current) {const y = next * rowHeight; if (y < list.current.scrollTop) list.current.scrollTop = y; else if (y + rowHeight > list.current.scrollTop + viewportHeight) list.current.scrollTop = y + rowHeight - viewportHeight; setScrollTop(list.current.scrollTop);}
    }
  }
  const typeOptions = [...['all', 'folders', 'images', 'pdf'].map(key => FILE_CATEGORIES.find(option => option.key === key)!), ...FILE_CATEGORIES.filter(option => !['all', 'folders', 'images', 'pdf'].includes(option.key))];
  return <main className="app-shell file-search-shell" onKeyDown={keyboard} onClick={() => setMenu(null)}>
    <WorkspaceHeader onFeatures={onFeatures} view="files" recording={recording} status={recording ? '正在记录' : '已暂停记录'} tone={recording ? 'connected' : 'paused'} onViewChange={view => {if (view === 'clipboard') onBack();}} onRecordingChange={onRecordingChange} onSettings={onSettings} />
    <WorkspaceSearch value={query} onChange={changeQuery} label="搜索本机文件" placeholder="搜索文件名 · 支持 Everything 多关键词与通配符" clearLabel="清空文件搜索" focusRequest={focusRequest} />
    <WorkspaceTypes label="文件类型" options={typeOptions} value={category} onChange={value => {setCategory(value as FileCategory); setOffset(0);}} />
    <WorkspaceScope label="文件搜索范围" onRefresh={() => {cache.current.clear(); setRevision(value => value + 1); void refreshEngine();}} filters={
      <form onSubmit={event => {event.preventDefault(); const form = new FormData(event.currentTarget); changeRoot(String(form.get('directory') ?? '') || null); event.currentTarget.closest('details')!.open = false;}}>
        <label>目录<input name="directory" key={rootPath} defaultValue={rootPath ?? ''} placeholder="完整目录路径" /></label><p>支持 Everything 多关键词、通配符与搜索表达式，目录范围包含子目录。</p>
        <div className="workspace-filter-actions"><button type="button" onClick={() => {changeRoot(null); setCategory('all');}}>重置</button><button type="submit">应用筛选</button></div>
      </form>
    }>
      <FolderOpen size={16} /><select aria-label="搜索目录" value={rootPath ?? ''} onChange={event => {if (event.target.value === '__choose__') {event.currentTarget.value = rootPath ?? ''; void chooseRoot();} else changeRoot(event.target.value || null);}}><option value="">全部目录</option>{options.recent_dirs.map(path => <option key={path} value={path}>{path}</option>)}{rootPath && !options.recent_dirs.includes(rootPath) && <option>{rootPath}</option>}<option value="__choose__">选择目录…</option></select>
    </WorkspaceScope>
    <WorkspaceResultsToolbar className="file-results-toolbar" information={loading ? '正在搜索…' : page ? '共 ' + page.total.toLocaleString() + ' 条' : '文件搜索'} sort={<select aria-label="文件排序" value={options.sort} onChange={event => {save({...optionsRef.current, sort: event.target.value as FileSort}); setOffset(0);}}>{SORTS.map(sort => <option key={sort.key} value={sort.key}>{sort.label}</option>)}</select>} density={options.compact_results ? 'compact' : 'comfortable'} onDensityChange={value => {save({...optionsRef.current, compact_results: value === 'compact'}); if (list.current) list.current.scrollTop = 0; setScrollTop(0);}} preview={options.preview_enabled} onPreviewChange={value => save({...optionsRef.current, preview_enabled: value})} />
    {engine?.state !== 'ready' ? <section className="file-engine-empty"><Search size={42} /><h2>连接 Everything</h2><p role="status">{message}</p><div className="file-detail-actions">
      {engine?.exePath && <button disabled={starting} onClick={() => void startEngine()}>{starting ? '正在启动…' : '启动 Everything'}</button>}
      <button onClick={() => void chooseEngine()}>选择 Everything.exe</button><button onClick={() => void refreshEngine()}>重新检测</button><button onClick={() => {if (isTauri()) void openEverythingDownload().catch(e => setMessage(getErrorMessage(e, '无法打开下载页面'))); else window.open('https://www.voidtools.com/downloads/', '_blank', 'noopener,noreferrer');}}>官方下载</button>
    </div><p className="file-hint">文件搜索复用已安装的 Everything。前端预览模式无法查询本机索引。</p></section> : <>
      <WorkspaceSplitPane className="file-search-grid" preview={options.preview_enabled} ratio={previewRatio} onRatioChange={setPreviewRatio} label="调整文件预览宽度" details={<PreviewPane key={selected?.token ?? 'empty'} file={selected} enabled windowVisible={windowVisible} report={setMessage} />}><div className="workspace-results-panel file-results-panel"><div className="file-results" ref={list} role="listbox" aria-label="文件搜索结果" aria-busy={loading} onScroll={e => setScrollTop(e.currentTarget.scrollTop)}>
          {loading && <WorkspaceState title="正在搜索…" />}
          {!loading && !page?.items.length && <WorkspaceState title={message}><button onClick={() => setRevision(value => value + 1)}>重新搜索</button></WorkspaceState>}
          <div style={{height: (page?.items.length ?? 0) * rowHeight, position: 'relative'}}><div style={{transform: `translateY(${virtual.offsetTop}px)`}}>{page?.items.slice(virtual.startIndex, virtual.endIndex).map(file => <div key={file.token} role="option" tabIndex={0} onFocus={event => {if (event.target === event.currentTarget) setSelected(file);}} onKeyDown={event => {if (event.target === event.currentTarget && event.key === " ") {event.preventDefault(); setSelected(file);}}} aria-selected={selected?.token === file.token} style={{height: rowHeight}} className={`workspace-row file-result ${options.compact_results ? 'compact' : ''} ${selected?.token === file.token ? 'selected' : ''}`} onClick={() => setSelected(file)} onDoubleClick={() => void operate(file, 'open')} onContextMenu={e => {e.preventDefault(); setSelected(file); setMenu({x: Math.min(e.clientX, window.innerWidth - 190), y: Math.min(e.clientY, window.innerHeight - 150), file});}}>
            <WorkspaceRowContent icon={<span className="file-result-icon"><FileIcon file={file} /></span>} title={<strong>{file.name}</strong>} metadata={<span className="file-result-description" title={file.fullPath}>{file.isDirectory ? '文件夹' : fileSize(file.size)} · {date(file.modifiedAt)} · {file.fullPath}</span>} trailing={<button className="item-preview-button" aria-label={'预览文件：' + file.name} onClick={event => {event.stopPropagation(); setSelected(file);}} onDoubleClick={event => event.stopPropagation()}><Eye size={15} /></button>} /></div>)}
          </div></div></div></div></WorkspaceSplitPane>
    </>}
    <WorkspaceStatusBar message={<>{engine?.version && 'Everything ' + engine.version + ' · '}{message}{engine?.state === 'ready' && !engine.fastSorts.includes(options.sort) && ' · 当前排序未建立快速索引，可能较慢'}{page && page.effectiveSort !== options.sort && ' · 实际排序：' + SORTS.find(sort => sort.key === page.effectiveSort)?.label}</>} progress={engine?.state === 'ready' ? <div className="file-pagination"><button disabled={loading || offset === 0} onClick={() => setOffset(o => Math.max(0, o - 50))}>上一页</button><input type="number" min={1} max={Math.max(1, Math.ceil((page?.total ?? 0) / 50))} aria-label="结果页码" value={jump} onChange={e => setJump(e.target.value)} onKeyDown={e => {if (e.key === 'Enter') {e.stopPropagation(); setOffset(filePageOffset(jump, page?.total ?? 0));}}} onBlur={() => setOffset(filePageOffset(jump, page?.total ?? 0))} /><span>/ {Math.max(1, Math.ceil((page?.total ?? 0) / 50))}</span><button disabled={loading || page?.nextOffset == null} onClick={() => setOffset(page!.nextOffset!)}>下一页</button></div> : <span>单击预览 · 双击打开</span>} />
    {menu && <div className="context-menu file-context-menu" style={{left: menu.x, top: menu.y}} onClick={e => e.stopPropagation()}><button onClick={() => void operate(menu.file, 'open')}>打开</button><button onClick={() => void operate(menu.file, 'reveal')}>定位所在目录</button><button onClick={() => void operate(menu.file, 'copy')}>复制完整路径</button>{menu.file.isDirectory && <button onClick={() => {changeRoot(menu.file.fullPath); setMenu(null);}}>在此目录搜索</button>}</div>}
  </main>;
}
