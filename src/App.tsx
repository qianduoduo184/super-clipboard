import { lazy, Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { convertFileSrc, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  Clipboard,
  Copy,
  ClipboardPaste,
  FileText,
  Eye,
  GripVertical,
  Heart,
  Image,
  Pin,
  SlidersHorizontal,
  Trash2,
  X,
} from 'lucide-react';
import {
  filterItems,
  getTypeLabel,
  getVisibleFilters,
  getVisualPreview,
  reorderItemsByDrag,
  reorderNavFiltersByDrag,
  sortItemsByUpdatedTime,
} from './lib/clipboard-model';
import {
  calculateVariableVirtualWindow,
  boundHistoryPages,
  mergeHistoryPage,
  moveSelection,
  shouldLoadNextHistoryPage,
} from './lib/history-ui';
import { applyThemeMode, getErrorMessage, mergeSettings, shouldCheckForUpdatesToday, toLocalDateString } from './lib/settings-model';
import SettingsView from './features/settings/SettingsView';
import { applyAppearance } from './lib/appearance';
import ImagePreview from './components/ImagePreview';
import TextPreview from './components/TextPreview';
import {hideMainWindow, showMainWindow} from './lib/main-window';
import WorkspaceHeader from './components/WorkspaceHeader';
import WorkspaceSearch from './components/WorkspaceSearch';
import {WorkspaceTypes, WorkspaceScope, WorkspaceResultsToolbar, WorkspaceSplitPane, WorkspaceRowContent, WorkspaceDetails, WorkspaceActionBar, WorkspaceStatusBar, WorkspaceState} from './components/WorkspaceLayout';
import {workspaceRowHeight, searchFields, updateSearchFields, type WorkspaceDensity} from './lib/workspace-model';
import ProductivityPanel from './features/productivity/ProductivityPanel';
import {applyProductivityOptions,maskPreview,numberPasteIndex} from './lib/productivity';
import {defaultOptions,type ProductivitySettings} from './features/productivity/types';
import {reclaimResources,showEdgeDock} from './features/history/api';
const FileSearchView = lazy(() => import('./features/file-search/FileSearchView'));
import type {FileSearchSession} from './features/file-search/FileSearchView';
import {
  advanceImageFallback,
  beginDetailRequest,
  createImageFallbackState,
  createItemIdentity,
  getDetailDisplayContent,
  getImageFallbackPath,
  isDetailResponseCurrent,
  mapBackendCapacityStatus,
  reconcileDetailSlot,
  reconcileImageFallbackState,
  resolveDetailResponse,
  reduceCapacityStatus,
  selectDetailLoadStatus,
  type BackendClipboardCapacityStatus,
  type ClipboardCapacityStatus,
  type DetailLoadStatus,
  type DetailRequest,
  type DetailSlot,
  type ItemIdentity,
  type ViewClipboardItem,
} from './lib/clipboard-adapter';
import {
  batchDeleteItem,
  batchPasteItems,
  batchToggleFavorite,
  copyItem,
  checkForUpdates,
  deleteItem as deleteBackendItem,
  getClipboardStatus,
  getItemDetail,
  getSettings,
  installUpdate,
  pasteItem,
  reorderItems,
  searchItems,
  setRecordingEnabled,
  toggleFavorite as toggleBackendFavorite,
  togglePin as toggleBackendPin,
  type SearchCursor,
  updateSettings,
} from './features/history/api';

type ClipboardType = 'text' | 'html' | 'image' | 'files';
type FilterType = 'all' | 'favorites' | ClipboardType;

type ClipboardItem = ViewClipboardItem;

const seedItems: ClipboardItem[] = [
  {
    id: '1',
    hash: 'seed-1',
    type: 'text',
    preview: 'SQLite WAL 模式 + FTS5 搜索，保证大量历史记录下仍能快速返回首屏。',
    contentPath: null,
    thumbnailPath: null,
    favorite: true,
    pinned: false,
    updatedAt: Date.now() - 1000 * 60 * 2,
    size: '112 B',
    source: 'VS Code',
  },
  {
    id: '2',
    hash: 'seed-2',
    type: 'image',
    preview: 'screenshot-2026-06-08.png',
    contentPath: null,
    thumbnailPath: null,
    favorite: false,
    pinned: false,
    updatedAt: Date.now() - 1000 * 60 * 18,
    size: '1.8 MB',
    source: 'Snipping Tool',
  },
  {
    id: '3',
    hash: 'seed-3',
    type: 'files',
    preview: '需求说明.docx, 架构草图.png',
    contentPath: null,
    thumbnailPath: null,
    favorite: false,
    pinned: false,
    updatedAt: Date.now() - 1000 * 60 * 42,
    size: '2 个文件',
    source: 'Explorer',
  },
  {
    id: '4',
    hash: 'seed-4',
    type: 'html',
    preview: '<table><tr><td>CopyQ / Ditto / PasteBar 功能对比</td></tr></table>',
    contentPath: null,
    thumbnailPath: null,
    favorite: false,
    pinned: false,
    updatedAt: Date.now() - 1000 * 60 * 85,
    size: '624 B',
    source: 'Edge',
  },
];

const HISTORY_VIEWPORT_HEIGHT = 380;
type CachedHistoryPage = {cursor: SearchCursor | null; nextCursor: SearchCursor | null; items: ClipboardItem[]};

function formatTime(value: number) {
  const minutes = Math.max(1, Math.round((Date.now() - value) / 60000));
  if (minutes < 60) return `${minutes} 分钟前`;
  return `${Math.round(minutes / 60)} 小时前`;
}

function iconForType(type: ClipboardType) {
  if (type === 'image') return <Image size={16} />;
  if (type === 'files') return <FileText size={16} />;
  return <Clipboard size={16} />;
}

function HistoryListImage({ thumbnailPath, contentPath }: { thumbnailPath: string | null; contentPath: string | null }) {
  const [fallbackState, setFallbackState] = useState(() => createImageFallbackState(thumbnailPath, contentPath));
  const currentFallbackState = reconcileImageFallbackState(fallbackState, thumbnailPath, contentPath);
  const imagePath = getImageFallbackPath(currentFallbackState);

  useEffect(() => {
    setFallbackState((current) => reconcileImageFallbackState(current, thumbnailPath, contentPath));
  }, [contentPath, thumbnailPath]);

  if (!imagePath) return <Image size={16} />;

  return (
    <img
      src={convertFileSrc(imagePath)}
      alt=""
      loading="lazy"
      decoding="async"
      onError={() => setFallbackState(advanceImageFallback(currentFallbackState))}
    />
  );
}

function useDebouncedValue<T>(value: T, delay: number) {
  const [debouncedValue, setDebouncedValue] = useState(value);

  useEffect(() => {
    const timer = window.setTimeout(() => setDebouncedValue(value), delay);
    return () => window.clearTimeout(timer);
  }, [delay, value]);

  return debouncedValue;
}

export default function App() {
  const [activeView, setActiveView] = useState<'clipboard' | 'files'>(() => import.meta.env.DEV && window.location.hash === '#files' ? 'files' : 'clipboard');
  const activeViewRef = useRef(activeView);
  const fileSearchSession = useRef<FileSearchSession | null>(null);
  const [workspaceFocusRequest, setWorkspaceFocusRequest] = useState(0);
  activeViewRef.current = activeView;
  useEffect(() => {
    let disposed = false;
    const unlisteners: (() => void)[] = [];
    for (const [event, view] of [['open-clipboard', 'clipboard'], ['open-file-search', 'files']] as const) {
      void listen(event, () => {setWindowVisible(true); setActiveView(view); setSettingsOpen(false); setWorkspaceFocusRequest(value => value + 1);}).then(value => {if (disposed) value(); else unlisteners.push(value);}).catch(() => {});
    }
    return () => {disposed = true; unlisteners.forEach(unlisten => unlisten());};
  }, []);
  const [query, setQuery] = useState('');
  const [activeFilter, setActiveFilter] = useState<FilterType>('all');
  const [recording, setRecording] = useState(true);
  const [previewEnabled, setPreviewEnabled] = useState(true);
  const [density, setDensity] = useState<WorkspaceDensity>('compact');
  const [favoriteOnly, setFavoriteOnly] = useState(false);
  const [manageRows, setManageRows] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [featuresOpen,setFeaturesOpen]=useState(false);
  const featuresOpenRef=useRef(false); featuresOpenRef.current=featuresOpen;
  const [featureOptions,setFeatureOptions]=useState<ProductivitySettings>(defaultOptions);
  const [windowVisible, setWindowVisible] = useState(() => !isTauri());
  const historyVisible = windowVisible && !featuresOpen && !settingsOpen && activeView === 'clipboard';
  const historyVisibleRef = useRef(historyVisible);
  historyVisibleRef.current = historyVisible;
  const pasteBusyRef = useRef(false);
  const pasteDismissRevisionRef = useRef(0);
  const historyDirtyRef = useRef(true);
  const historyEventRevisionRef = useRef(0);
  const lastHistoryQueryRef = useRef<string | null>(null);
  const [items, setItems] = useState(seedItems);
  const [selectedId, setSelectedId] = useState<string | undefined>(seedItems[0]?.id);
  const [detailSlot, setDetailSlot] = useState<DetailSlot | null>(null);
  const [detailLoadStatus, setDetailLoadStatus] = useState<DetailLoadStatus>({
    identity: null,
    loading: false,
    error: null,
  });
  const [scrollTop, setScrollTop] = useState(0);
  const [backendAvailable, setBackendAvailable] = useState(true);
  const [statusMessage, setStatusMessage] = useState('正在连接本地剪贴板服务');
  const [capacityStatus, setCapacityStatus] = useState<ClipboardCapacityStatus>({
    blocked: false,
    message: '',
    requiredAdditional: 0,
    revision: -1,
  });
  const [refreshVersion, setRefreshVersion] = useState(0);
  const [nextHistoryCursor, setNextHistoryCursor] = useState<SearchCursor | null>(null);
  const [loadingMoreHistory, setLoadingMoreHistory] = useState(false);
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [navFiltersConfig, setNavFiltersConfig] = useState<{ visible: string[] }>({ visible: ['all', 'favorites', 'text', 'image', 'files'] });
  const [navConfigOpen, setNavConfigOpen] = useState(false);
  const [draggingFilterKey, setDraggingFilterKey] = useState<string | null>(null);
  const [contextMenu, setContextMenu] = useState<{ x: number; y: number; item: ClipboardItem } | null>(null);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [lastClickedId, setLastClickedId] = useState<string | null>(null);
  const [delimiter, setDelimiter] = useState<string>('\n');
  const [customDelimiter, setCustomDelimiter] = useState<string>('');

  function toggleSelect(id: string) {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
    setLastClickedId(id);
    setSelectedId(id);
  }

  function selectRange(id: string) {
    if (!lastClickedId) {
      toggleSelect(id);
      return;
    }
    const visible = visibleItems.map((item) => item.id);
    const fromIdx = visible.indexOf(lastClickedId);
    const toIdx = visible.indexOf(id);
    if (fromIdx === -1 || toIdx === -1) {
      toggleSelect(id);
      return;
    }
    const start = Math.min(fromIdx, toIdx);
    const end = Math.max(fromIdx, toIdx);
    const rangeIds = visible.slice(start, end + 1);
    setSelectedIds((prev) => {
      const next = new Set(prev);
      rangeIds.forEach((rId) => next.add(rId));
      return next;
    });
    setSelectedId(id);
  }

  function selectAll() {
    setSelectedIds(new Set(visibleItems.map((item) => item.id)));
  }

  function clearSelection() {
    setSelectedIds(new Set());
    setLastClickedId(null);
  }

  async function handleBatchPaste() {
    if (selectedIds.size === 0) return;
    const orderedSelectedIds = visibleItems
      .filter((item) => selectedIds.has(item.id))
      .map((item) => item.id);
    if (orderedSelectedIds.length === 0) return;

    const activeDelimiter = delimiter === 'custom' ? customDelimiter : delimiter;
    if (backendAvailable) {
      await runPaste(() => batchPasteItems(orderedSelectedIds, activeDelimiter), () => {
        setStatusMessage(`已拼接粘贴 ${orderedSelectedIds.length} 项记录`);
        clearSelection();
      }, '批量粘贴失败');
      return;
    }

    const selectedItems = visibleItems.filter((item) => selectedIds.has(item.id));
    const text = selectedItems.map((item) => item.preview).join(activeDelimiter);
    await navigator.clipboard?.writeText(text);
    setStatusMessage(`已复制 ${orderedSelectedIds.length} 项（演示模式）`);
  }

  async function handleBatchDelete() {
    if (selectedIds.size === 0) return;
    const idsToDel = Array.from(selectedIds);
    if (backendAvailable) {
      try {
        await batchDeleteItem(idsToDel);
        setStatusMessage(`已删除 ${idsToDel.length} 项记录`);
      } catch (error) {
        setStatusMessage(getErrorMessage(error, '批量删除失败'));
      }
    }
    setItems((current) => current.filter((item) => !selectedIds.has(item.id)));
    if (selectedId && selectedIds.has(selectedId)) {retainedSelectedRef.current = null; setSelectedId(undefined);}
    clearSelection();
  }

  async function handleBatchFavorite(fav: boolean) {
    if (selectedIds.size === 0) return;
    const idsToFav = Array.from(selectedIds);
    if (backendAvailable) {
      try {
        await batchToggleFavorite(idsToFav, fav);
        setStatusMessage(fav ? `已收藏 ${idsToFav.length} 项` : `已取消收藏 ${idsToFav.length} 项`);
      } catch (error) {
        setStatusMessage(getErrorMessage(error, '批量收藏失败'));
      }
    }
    setItems((current) =>
      current.map((item) => (selectedIds.has(item.id) ? { ...item, favorite: fav } : item))
    );
    if (backendAvailable) {
      setRefreshVersion((current) => current + 1);
    }
  }
  const [previewPaneWidth, setPreviewPaneWidth] = useState(0.47);
    const historyListRef = useRef<HTMLDivElement | null>(null);
  const historyPagesRef = useRef<CachedHistoryPage[]>([]);
  const earlierHistoryCursorsRef = useRef<(SearchCursor | null)[]>([]);
  const retainedSelectedRef = useRef<ClipboardItem | null>(null);
  const pendingHistoryScrollRef = useRef<number | null>(null);
  useLayoutEffect(() => {
    const position = pendingHistoryScrollRef.current;
    if (position === null || !historyListRef.current) return;
    pendingHistoryScrollRef.current = null;
    historyListRef.current.scrollTop = position;
    setScrollTop(position);
  }, [items]);
  const historyScrollFrameRef = useRef<number | null>(null);
  const [historyViewportHeight, setHistoryViewportHeight] = useState(HISTORY_VIEWPORT_HEIGHT);
  useEffect(() => {
    const container = historyListRef.current;
    if (!container) return;
    const observer = new ResizeObserver(() => setHistoryViewportHeight(Math.max(1, container.clientHeight)));
    observer.observe(container);
    return () => observer.disconnect();
  }, [activeView, settingsOpen, featuresOpen]);
  useEffect(() => () => {
    if (historyScrollFrameRef.current !== null) window.cancelAnimationFrame(historyScrollFrameRef.current);
  }, []);
  useLayoutEffect(() => {
    if (historyVisible && historyListRef.current) historyListRef.current.scrollTop = scrollTop;
  }, [activeView, settingsOpen, featuresOpen]);
  const detailRequestRef = useRef<DetailRequest>({ identity: null, generation: 0 });
  const historyRequestGenerationRef = useRef(0);
  const loadingMoreHistoryRef = useRef(false);
  const selectedIdentityRef = useRef<ItemIdentity | null>(null);
  const debouncedQuery = useDebouncedValue(query, 100);

  // Track the latest settingsOpen for the blur handler (registered once with []).
  const settingsOpenRef = useRef(settingsOpen);
  settingsOpenRef.current = settingsOpen;

  const filters = getVisibleFilters(navFiltersConfig).filter(filter => filter.key !== 'favorites');
  if (!filters.some(filter => filter.key === 'html')) filters.push({key: 'html', label: 'HTML'});

  const statusTone = capacityStatus.blocked || !backendAvailable
    ? 'warning'
    : recording
      ? 'connected'
      : 'paused';

  useEffect(() => {
    getSettings()
      .then((settings) => {
        const mergedSettings = mergeSettings(settings);
        applyThemeMode(mergedSettings.theme_mode);
        applyAppearance(mergedSettings.appearance);
        setFeatureOptions(mergedSettings.productivity??defaultOptions);applyProductivityOptions(mergedSettings.productivity);
        setRecording(mergedSettings.recording_enabled);
        setPreviewEnabled(mergedSettings.preview_enabled);
        setNavFiltersConfig(mergedSettings.nav_filters_config);
        const today = toLocalDateString(new Date());
        if (shouldCheckForUpdatesToday(settings.auto_update_enabled, settings.last_update_check_date, today)) {
          void checkForUpdates()
            .then((update) => {
              if (!update.available) {
                // Silently skip - no need to notify user on every startup
                return;
              }
              const confirmed = window.confirm(`发现新版本 ${update.version ?? ''}，是否现在更新？`);
              if (confirmed) {
                void installUpdate();
              }
            })
            .catch((error) => {
              // Silently ignore update check failures to avoid disrupting users
              // Users can manually check via Settings if needed
              const message = getErrorMessage(error, '');
              if (message) {
                console.info('Auto update check skipped:', message);
              }
            });
        }
      })
      .catch(() => {
        applyThemeMode('light');
      });
  }, []);

  useEffect(() => {
    let ignore = false;
    let unlistenCapacity: (() => void) | undefined;
    const applyCapacityStatus = (status: ClipboardCapacityStatus) => {
      setCapacityStatus((current) => reduceCapacityStatus(current, status));
    };

    async function subscribeThenQueryCapacityStatus() {
      try {
        const nextUnlisten = await listen<BackendClipboardCapacityStatus>(
          'clipboard-status',
          ({ payload }) => applyCapacityStatus(mapBackendCapacityStatus(payload)),
        );
        if (ignore) {
          nextUnlisten();
          return;
        }
        unlistenCapacity = nextUnlisten;
      } catch {
        // Query still provides the persisted startup state when event registration fails.
      }
      try {
        const queried = await getClipboardStatus();
        if (!ignore) applyCapacityStatus(queried);
      } catch {
        // Other backend calls own the connection fallback; keep the latest event/status here.
      }
    }

    void subscribeThenQueryCapacityStatus();
    return () => {
      ignore = true;
      unlistenCapacity?.();
    };
  }, []);

  useEffect(() => {
    let ignore = false;
    let unlistenClipboard: (() => void) | undefined;
    let unlistenSettings: (() => void) | undefined;
    let refreshTimer: number | undefined;

    listen('clipboard-changed', () => {
      historyDirtyRef.current = true;
      historyEventRevisionRef.current += 1;
      if (!historyVisibleRef.current || refreshTimer !== undefined) return;
      refreshTimer = window.setTimeout(() => {
        refreshTimer = undefined;
        if (!ignore && historyVisibleRef.current) setRefreshVersion((current) => current + 1);
      }, 80);
    })
      .then((nextUnlisten) => {
        if (ignore) {
          nextUnlisten();
          return;
        }
        unlistenClipboard = nextUnlisten;
      })
      .catch(() => {
        setBackendAvailable(false);
      });

    listen('open-settings', () => {
      setSettingsOpen(true);
    })
      .then((nextUnlisten) => {
        if (ignore) {
          nextUnlisten();
          return;
        }
        unlistenSettings = nextUnlisten;
      })
      .catch(() => {});

    return () => {
      ignore = true;
      window.clearTimeout(refreshTimer);
      unlistenClipboard?.();
      unlistenSettings?.();
    };
  }, []);

  // Native visibility also covers Esc, paste, tray and the window close button.
  useEffect(() => {
    if (!isTauri()) return;
    let unlistenBlur: (() => void) | undefined;
    let unlistenVisibility: (() => void) | undefined;
    let disposed = false;
    let visibilityRevision = 0;
    const currentWindow = getCurrentWindow();
    void listen<boolean>('main-window-visibility', ({payload}) => {
      ++visibilityRevision;
      setWindowVisible(payload);
    }).then(unlisten => {if (disposed) unlisten(); else unlistenVisibility = unlisten;}).catch(() => {});
    void currentWindow.isVisible().then(visible => {
      if (!disposed && visibilityRevision === 0) setWindowVisible(visible);
    }).catch(() => {});

    currentWindow
      .onFocusChanged(({ payload: focused }) => {
        // Restoring the external paste target changes focus too. Its hide/show
        // belongs to runPaste, so blur must not invalidate that operation.
        if (!focused && pasteBusyRef.current) return;
        const revision = ++visibilityRevision;
        if (focused) setWindowVisible(true);
        if (!focused && !featuresOpenRef.current && !settingsOpenRef.current && activeViewRef.current === 'clipboard') {
          setWindowVisible(false);
          void hideMainWindow().catch(() => {
            if (!disposed) void currentWindow.isVisible().then(setWindowVisible).catch(() => {});
          });
        } else if (!focused) {
          void currentWindow.isVisible().then(visible => {
            if (!disposed && revision === visibilityRevision) setWindowVisible(visible);
          }).catch(() => {});
        }
      })
      .then((unlisten) => {
        unlistenBlur = unlisten;
      })
      .catch((error) => {
        console.error('Failed to listen to window blur:', error);
      });

    return () => {
      disposed = true;
      unlistenBlur?.();
      unlistenVisibility?.();
    };
  }, []);


  useEffect(() => {
    if (!historyVisible) return;
    const queryKey = JSON.stringify([activeFilter, favoriteOnly, debouncedQuery, refreshVersion]);
    if (!historyDirtyRef.current && lastHistoryQueryRef.current === queryKey) return;
    historyDirtyRef.current = true;
    const eventRevision = historyEventRevisionRef.current;
    let ignore = false;
    const generation = historyRequestGenerationRef.current + 1;
    historyRequestGenerationRef.current = generation;
    loadingMoreHistoryRef.current = true;
    setLoadingMoreHistory(true);
    setNextHistoryCursor(null);

    searchItems(debouncedQuery, activeFilter, null, favoriteOnly)
      .then((page) => {
        if (ignore || historyRequestGenerationRef.current !== generation) return;
        const nextItems = page.items;
        historyPagesRef.current = [{cursor: null, nextCursor: page.nextCursor, items: nextItems}];
        earlierHistoryCursorsRef.current = [];
        retainedSelectedRef.current = null;
        lastHistoryQueryRef.current = queryKey;
        historyDirtyRef.current = historyEventRevisionRef.current !== eventRevision;
        setItems(nextItems);
        setNextHistoryCursor(page.nextCursor);
        loadingMoreHistoryRef.current = false;
        setLoadingMoreHistory(false);
        setBackendAvailable(true);
        setStatusMessage(nextItems.length === 0 ? '暂无剪贴板记录' : '已连接本地剪贴板服务');
        setScrollTop(0);
        // Keep the DOM scroll position in sync with the reset state. Without this the
        // container can stay scrolled (e.g. 800px) while the virtual window renders from
        // the top, leaving the viewport blank after the window is hidden and reopened.
        if (historyListRef.current) {
          historyListRef.current.scrollTop = 0;
        }
      })
      .catch(() => {
        if (ignore || historyRequestGenerationRef.current !== generation) return;
        setBackendAvailable(false);
        setNextHistoryCursor(null);
        loadingMoreHistoryRef.current = false;
        setLoadingMoreHistory(false);
        setStatusMessage('未连接 Tauri 后端，当前显示示例数据');
        const orderedSeedItems = sortItemsByUpdatedTime(seedItems);
        setItems(filterItems(orderedSeedItems, { type: activeFilter, query: debouncedQuery }).filter(item => !favoriteOnly || item.favorite) as ClipboardItem[]);
      });

    return () => {
      ignore = true;
    };
  }, [activeFilter, favoriteOnly, debouncedQuery, refreshVersion, historyVisible]);

  async function loadNextHistoryPage() {
    const cursor = nextHistoryCursor;
    if (!historyVisible || !backendAvailable || !cursor || loadingMoreHistoryRef.current) return;

    const generation = historyRequestGenerationRef.current;
    loadingMoreHistoryRef.current = true;
    setLoadingMoreHistory(true);
    try {
      const page = await searchItems(debouncedQuery, activeFilter, cursor, favoriteOnly);
      if (historyRequestGenerationRef.current !== generation) return;
      applyHistoryPage({cursor, nextCursor: page.nextCursor, items: page.items}, 'next');
    } catch (error) {
      if (historyRequestGenerationRef.current === generation) {
        setStatusMessage(getErrorMessage(error, '加载更多历史记录失败'));
      }
    } finally {
      if (historyRequestGenerationRef.current === generation) {
        loadingMoreHistoryRef.current = false;
        setLoadingMoreHistory(false);
      }
    }
  }

  function applyHistoryPage(page: CachedHistoryPage, direction: 'next' | 'previous') {
    const currentById = new Map(items.map(item => [item.id, item]));
    const currentPages = historyPagesRef.current.map(cached => ({...cached, items: cached.items.filter(item => currentById.has(item.id)).map(item => currentById.get(item.id)!)}));
    const result = boundHistoryPages(direction === 'next' ? [...currentPages, page] : [page, ...currentPages], direction);
    historyPagesRef.current = result.pages;
    if (direction === 'next') earlierHistoryCursorsRef.current.push(...result.removed.map(removed => removed.cursor));
    else earlierHistoryCursorsRef.current.pop();
    const height = (rows: ClipboardItem[]) => rows.reduce((sum, row) => sum + workspaceRowHeight(density), 0);
    const delta = direction === 'next' ? -height(result.removed.flatMap(removed => removed.items)) : height(page.items);
    pendingHistoryScrollRef.current = Math.max(0, (historyListRef.current?.scrollTop ?? scrollTop) + delta);
    setItems(result.pages.reduce<ClipboardItem[]>((all, cached) => mergeHistoryPage(all, cached.items), []));
    setNextHistoryCursor(result.pages[result.pages.length - 1]?.nextCursor ?? null);
  }

  async function loadPreviousHistoryPage() {
    if (!historyVisible || !backendAvailable || !earlierHistoryCursorsRef.current.length || loadingMoreHistoryRef.current) return;
    const cursor = earlierHistoryCursorsRef.current[earlierHistoryCursorsRef.current.length - 1];
    const generation = historyRequestGenerationRef.current;
    loadingMoreHistoryRef.current = true; setLoadingMoreHistory(true);
    try {
      const page = await searchItems(debouncedQuery, activeFilter, cursor, favoriteOnly);
      if (historyRequestGenerationRef.current !== generation) return;
      applyHistoryPage({cursor, nextCursor: page.nextCursor, items: page.items}, 'previous');
    } catch (error) {
      if (historyRequestGenerationRef.current === generation) setStatusMessage(getErrorMessage(error, '加载较早记录失败'));
    } finally {
      if (historyRequestGenerationRef.current === generation) {loadingMoreHistoryRef.current = false; setLoadingMoreHistory(false);}
    }
  }

  function handleHistoryScroll(container: HTMLDivElement) {
    if (historyScrollFrameRef.current !== null) return;
    historyScrollFrameRef.current = window.requestAnimationFrame(() => {
      historyScrollFrameRef.current = null;
      if (historyListRef.current !== container) return;
      const nextWindow = calculateVariableVirtualWindow({cumulativeHeights: cumulativeHeightsRef.current, scrollTop: container.scrollTop, viewportHeight: container.clientHeight});
      const current = virtualWindowRef.current;
      if (nextWindow.startIndex !== current.startIndex || nextWindow.endIndex !== current.endIndex) setScrollTop(container.scrollTop);
      if (container.scrollTop <= 100 && earlierHistoryCursorsRef.current.length) {void loadPreviousHistoryPage(); return;}
      if (shouldLoadNextHistoryPage({
      scrollTop: container.scrollTop,
      clientHeight: container.clientHeight,
      scrollHeight: container.scrollHeight,
      hasNextPage: nextHistoryCursor !== null,
      loading: loadingMoreHistory,
      })) void loadNextHistoryPage();
    });
  }

  const visibleItems = useMemo(() => filterItems(items, { type: 'all', query: '' }) as ClipboardItem[], [items]);

  const itemHeights = useMemo(() =>
    visibleItems.map(() => workspaceRowHeight(density)),
    [visibleItems, density]
  );

  const cumulativeHeights = useMemo(() => {
    const heights = [0];
    for (let i = 0; i < itemHeights.length; i++) {
      heights.push(heights[i] + itemHeights[i]);
    }
    return heights;
  }, [itemHeights]);

  const totalHeight = cumulativeHeights[cumulativeHeights.length - 1] || 0;
  const cumulativeHeightsRef = useRef(cumulativeHeights);
  cumulativeHeightsRef.current = cumulativeHeights;

  const virtualWindow = useMemo(() => calculateVariableVirtualWindow({cumulativeHeights, scrollTop, viewportHeight: historyViewportHeight}), [scrollTop, cumulativeHeights, historyViewportHeight]);
  const virtualWindowRef = useRef(virtualWindow);
  virtualWindowRef.current = virtualWindow;

  const virtualItems = windowVisible ? visibleItems.slice(virtualWindow.startIndex, virtualWindow.endIndex) : [];
  const selectedItem = visibleItems.find((item) => item.id === selectedId) ?? (retainedSelectedRef.current?.id === selectedId ? retainedSelectedRef.current : undefined) ?? visibleItems[0];
  if (selectedItem) retainedSelectedRef.current = selectedItem;
  const selectedIdentity = useMemo(
    () => selectedItem ? createItemIdentity(selectedItem) : null,
    [selectedItem?.hash, selectedItem?.id, selectedItem?.updatedAt],
  );
  selectedIdentityRef.current = selectedIdentity;
  const selectedDetailSlot = reconcileDetailSlot(detailSlot, selectedItem);
  const selectedDetail = selectedDetailSlot?.detail;
  const selectedDetailLoadStatus = selectDetailLoadStatus(detailLoadStatus, selectedIdentity);
  const detailDisplayContent = selectedItem
    ? getDetailDisplayContent(selectedItem, selectedDetail)
    : '';
  const detailImagePath = selectedDetail?.contentPath ?? selectedItem?.contentPath ?? null;

  useEffect(() => {
    setDetailSlot((current) => reconcileDetailSlot(current, selectedItem));
  }, [selectedItem]);

  useEffect(() => {
    const selectedItemId = selectedItem?.id;
    if (!historyVisible) {
      detailRequestRef.current = beginDetailRequest(detailRequestRef.current, null);
      return;
    }
    if (!previewEnabled || !backendAvailable || !selectedItemId || !selectedIdentity) {
      detailRequestRef.current = beginDetailRequest(detailRequestRef.current, null);
      setDetailSlot(null);
      setDetailLoadStatus({ identity: null, loading: false, error: null });
      return;
    }
    if (selectedDetail) {
      setDetailLoadStatus({ identity: selectedIdentity, loading: false, error: null });
      return;
    }

    const request = beginDetailRequest(detailRequestRef.current, selectedIdentity);
    detailRequestRef.current = request;
    setDetailLoadStatus({ identity: selectedIdentity, loading: true, error: null });

    getItemDetail(selectedItemId)
      .then((detail) => {
        if (!detail) {
          if (!isDetailResponseCurrent(detailRequestRef.current, request, selectedIdentityRef.current)) return;
          setDetailLoadStatus({ identity: selectedIdentity, loading: false, error: '详情加载失败' });
          return;
        }
        const nextSlot = resolveDetailResponse(
          detailRequestRef.current,
          request,
          selectedIdentityRef.current,
          detail,
        );
        if (!nextSlot) return;
        setDetailSlot(nextSlot);
        setDetailLoadStatus({ identity: nextSlot.identity, loading: false, error: null });
      })
      .catch(() => {
        if (!isDetailResponseCurrent(detailRequestRef.current, request, selectedIdentityRef.current)) return;
        setDetailLoadStatus({ identity: selectedIdentity, loading: false, error: '详情加载失败' });
      });

    return () => {
      if (detailRequestRef.current.generation === request.generation) {
        detailRequestRef.current = beginDetailRequest(detailRequestRef.current, null);
      }
    };
  }, [backendAvailable, previewEnabled, selectedDetail, selectedIdentity, selectedItem?.id, historyVisible]);

  useEffect(() => {
    if (!selectedItem && visibleItems[0]) {
      setSelectedId(visibleItems[0].id);
    }
  }, [selectedItem, visibleItems]);

  async function toggleFavorite(id: string) {
    if (backendAvailable) {
      await toggleBackendFavorite(id);
    }
    setItems((current) =>
      current.map((item) => (item.id === id ? { ...item, favorite: !item.favorite } : item)),
    );
    if (backendAvailable) {
      setRefreshVersion((current) => current + 1);
    }
  }

  async function togglePin(id: string) {
    if (backendAvailable) {
      await toggleBackendPin(id);
    }
    setItems((current) =>
      current.map((item) => (item.id === id ? { ...item, pinned: !item.pinned } : item)),
    );
    if (backendAvailable) {
      setRefreshVersion((current) => current + 1);
    }
  }

  async function deleteItem(id: string) {
    if (backendAvailable) {
      await deleteBackendItem(id);
    }
    if (selectedIdentityRef.current?.itemId === id) {
      retainedSelectedRef.current = null;
      detailRequestRef.current = beginDetailRequest(detailRequestRef.current, null);
      selectedIdentityRef.current = null;
      setDetailSlot(null);
      setDetailLoadStatus({ identity: null, loading: false, error: null });
    }
    setItems((current) => current.filter((item) => item.id !== id));
  }

  async function copySelectedItem() {
    if (!selectedItem) return;
    if (backendAvailable) {
      try {
        await copyItem(selectedItem.id);
        setStatusMessage('已复制到剪贴板');
      } catch (error) {
        setStatusMessage(getErrorMessage(error, '复制失败'));
      }
      return;
    }
    await navigator.clipboard?.writeText(selectedItem.preview);
  }

  useEffect(()=>{
    if (windowVisible || !isTauri()) return;
    if(featureOptions.launch_position==='edge') void showEdgeDock().catch(()=>{});
    const timer=window.setTimeout(()=>{setDetailSlot(null);void reclaimResources().catch(()=>{});},30000);
    return ()=>window.clearTimeout(timer);
  },[windowVisible]);

  async function pasteSelectedItem() {
    if (!selectedItem) return;
    await pasteAndHideItem(selectedItem);
  }

  async function pasteAndHideItem(item: ClipboardItem, plainText?: boolean) {
    if (backendAvailable) {
      await runPaste(async () => {
        setSelectedId(item.id);
        await pasteItem(item.id, plainText);
      }, () => {
        setStatusMessage('已粘贴当前记录');
      }, '粘贴失败');
      return;
    }
    setSelectedId(item.id);
    await navigator.clipboard?.writeText(item.preview);
  }

  async function runPaste(operation: () => Promise<void>, onSuccess: () => void, failureMessage: string) {
    if (pasteBusyRef.current || (isTauri() && !historyVisibleRef.current)) return;
    pasteBusyRef.current = true;
    const dismissRevision = pasteDismissRevisionRef.current;
    let hiddenRevision: number | undefined;
    try {
      hiddenRevision = await hideMainWindow();
      await operation();
      onSuccess();
    } catch (error) {
      setStatusMessage(getErrorMessage(error, failureMessage));
      if (hiddenRevision !== undefined && dismissRevision === pasteDismissRevisionRef.current) {
        await showMainWindow(hiddenRevision).catch(() => {});
      }
    } finally {
      pasteBusyRef.current = false;
    }
  }

  async function pasteListItem(item: ClipboardItem) {
    await pasteAndHideItem(item);
  }

  async function handleDropItem(targetId: string) {
    if (!draggingId) return;
    const currentIds = visibleItems.map((item) => item.id);
    const nextIds = reorderItemsByDrag(currentIds, draggingId, targetId);
    setDraggingId(null);
    if (nextIds.join('\0') === currentIds.join('\0')) return;

    setItems((current) => {
      const itemById = new Map(current.map((item) => [item.id, item]));
      const visibleIdSet = new Set(currentIds);
      const reorderedVisibleItems = nextIds
        .map((id) => itemById.get(id))
        .filter((item): item is ClipboardItem => Boolean(item));
      const remainingItems = current.filter((item) => !visibleIdSet.has(item.id));
      return [...reorderedVisibleItems, ...remainingItems];
    });
    if (backendAvailable) {
      try {
        await reorderItems(nextIds);
        setStatusMessage('排序已保存');
        setRefreshVersion((current) => current + 1);
      } catch (error) {
        setStatusMessage(getErrorMessage(error, '排序保存失败'));
        setRefreshVersion((current) => current + 1);
      }
    }
  }

  function handleKeyboard(event: React.KeyboardEvent<HTMLElement>) {
    if (event.key === 'Escape') {
      event.preventDefault();
      const openMenu = event.currentTarget.querySelector<HTMLDetailsElement>('.workspace-filter-menu[open], .workspace-action-menu[open]');
      if (openMenu) {openMenu.open = false; openMenu.querySelector('summary')?.focus(); return;}
      if (contextMenu) {
        setContextMenu(null);
      } else if (navConfigOpen) {
        setNavConfigOpen(false);
      } else if (selectedIds.size > 0) {
        clearSelection();
      } else if (query) {
        // Clear search query first
        setQuery('');
      } else {
        // Hide window and clear search
        ++pasteDismissRevisionRef.current;
        setQuery('');
        void hideMainWindow();
      }
      return;
    }

    if ((event.ctrlKey || event.metaKey) && (event.key === 'a' || event.key === 'A')) {
      const activeTag = document.activeElement?.tagName;
      if (activeTag !== 'INPUT' && activeTag !== 'TEXTAREA') {
        event.preventDefault();
        selectAll();
        return;
      }
    }

    if (settingsOpen || visibleItems.length === 0) return;
    const quickIndex=numberPasteIndex(event);
    if (event.repeat && (event.key === 'Enter' || quickIndex !== null)) {event.preventDefault(); return;}
    if(quickIndex!==null){event.preventDefault();const item=visibleItems[quickIndex];if(item) void pasteAndHideItem(item);return;}
    const target = event.target as HTMLElement;
    if (target.closest('button, details, .workspace-scope, [role="separator"]') || target.tagName === 'SELECT' || (target.tagName === 'INPUT' && (target as HTMLInputElement).type === 'checkbox')) return;
    const ids = visibleItems.map((item) => item.id);

    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const direction = event.key === 'ArrowDown' ? 'down' : 'up';
      const nextId = moveSelection(ids, selectedItem?.id, direction);
      if (nextId) {
        setSelectedId(nextId);
      }
      return;
    }

    if (event.key === 'Enter') {
      event.preventDefault();
      if (selectedIds.size > 1) {
        void handleBatchPaste();
      } else {
        if(selectedItem) void pasteAndHideItem(selectedItem,event.shiftKey);
      }
      return;
    }

    if (event.key === 'Delete') {
      event.preventDefault();
      if (selectedIds.size > 1) {
        void handleBatchDelete();
      } else if (selectedItem) {
        void deleteItem(selectedItem.id);
      }
    }
  }

  async function handleRecordingChange(nextRecording: boolean) {
    if (backendAvailable) {
      await setRecordingEnabled(nextRecording);
    }
    setRecording(nextRecording);
  }

  async function handleNavFilterToggle(filterKey: string, checked: boolean) {
    const nextVisible = checked
      ? [...navFiltersConfig.visible, filterKey]
      : navFiltersConfig.visible.filter((k) => k !== filterKey);
    const nextConfig = { visible: nextVisible };
    setNavFiltersConfig(nextConfig);

    if (backendAvailable) {
      try {
        const currentSettings = await getSettings();
        const mergedSettings = mergeSettings(currentSettings);
        const updatedSettings = { ...mergedSettings, nav_filters_config: nextConfig };
        await updateSettings(updatedSettings);
      } catch (error) {
        console.error('Failed to save nav filter config:', error);
      }
    }
  }

  async function handleNavFilterReorder(targetKey: string) {
    if (!draggingFilterKey || draggingFilterKey === targetKey) {
      setDraggingFilterKey(null);
      return;
    }

    const currentOrder = navFiltersConfig.visible;
    const nextOrder = reorderNavFiltersByDrag(currentOrder, draggingFilterKey, targetKey);
    if (nextOrder.join('\0') === currentOrder.join('\0')) {
      setDraggingFilterKey(null);
      return;
    }

    const nextConfig = { visible: nextOrder };
    setNavFiltersConfig(nextConfig);
    setDraggingFilterKey(null);

    if (backendAvailable) {
      try {
        const currentSettings = await getSettings();
        const mergedSettings = mergeSettings(currentSettings);
        const updatedSettings = { ...mergedSettings, nav_filters_config: nextConfig };
        await updateSettings(updatedSettings);
      } catch (error) {
        console.error('Failed to save nav filter order:', error);
      }
    }
  }

  if (featuresOpen) return <ProductivityPanel windowVisible={windowVisible} item={selectedItem??null} ids={[...selectedIds]} onClose={()=>setFeaturesOpen(false)} onChanged={()=>setRefreshVersion(v=>v+1)} onQuery={value=>{setActiveView('clipboard');setQuery(value);}} onOptions={setFeatureOptions} />;

  if (settingsOpen) {
    return (
      <SettingsView
        onBack={() => setSettingsOpen(false)}
        recording={recording}
        onRecordingChange={(value) => void handleRecordingChange(value)}
        onRecordingLoaded={setRecording}
        onSettingsChanged={(settings) => {
          fileSearchSession.current = null;
          setRecording(settings.recording_enabled);
          setPreviewEnabled(settings.preview_enabled);
          setNavFiltersConfig(settings.nav_filters_config);
        }}
        onHistoryCleared={() => {
          detailRequestRef.current = beginDetailRequest(detailRequestRef.current, null);
          selectedIdentityRef.current = null;
          setDetailSlot(null);
          setDetailLoadStatus({ identity: null, loading: false, error: null });
          setItems([]);
          setSelectedId(undefined);
          setRefreshVersion((current) => current + 1);
        }}
      />
    );
  }

  if (activeView === 'files') return <Suspense fallback={<main className="app-shell"><p>正在加载文件搜索…</p></main>}><FileSearchView session={fileSearchSession} windowVisible={windowVisible} onFeatures={()=>setFeaturesOpen(true)} onBack={() => setActiveView('clipboard')} onSettings={() => {fileSearchSession.current = null; setSettingsOpen(true);}} recording={recording} onRecordingChange={() => void handleRecordingChange(!recording)} focusRequest={workspaceFocusRequest} /></Suspense>;

  return (
    <main
      className="app-shell"
      onKeyDown={handleKeyboard}
      onContextMenu={(e) => {
        e.preventDefault();
        setContextMenu(null);
      }}
      onClick={() => setContextMenu(null)}
    >
      <WorkspaceHeader onFeatures={()=>setFeaturesOpen(true)} view="clipboard" recording={recording} status={recording ? '正在记录' : '已暂停记录'} tone={statusTone} onViewChange={setActiveView} onRecordingChange={() => void handleRecordingChange(!recording)} onSettings={() => setSettingsOpen(true)} />
      <WorkspaceSearch value={query} onChange={setQuery} label="搜索剪贴板记录" placeholder="搜索剪贴板内容或文件名" clearLabel="清空剪贴板搜索" focusRequest={workspaceFocusRequest} />

      <WorkspaceTypes label="剪贴板类型过滤" options={filters} value={activeFilter} onChange={value => setActiveFilter(value as FilterType)} optionProps={key => ({
        draggable: key !== 'all',
        onDragStart: event => {if (key === 'all') {event.preventDefault(); return;} setDraggingFilterKey(key); event.dataTransfer.effectAllowed = 'move'; event.dataTransfer.setData('text/plain', key);},
        onDragOver: event => {if (draggingFilterKey && draggingFilterKey !== key) event.preventDefault();},
        onDrop: event => {event.preventDefault(); if (draggingFilterKey && draggingFilterKey !== key) void handleNavFilterReorder(key);},
        onDragEnd: () => setDraggingFilterKey(null),
      })}>
        <button className="icon-button" title="配置导航过滤器" aria-label="配置导航过滤器" onClick={() => setNavConfigOpen(!navConfigOpen)}><SlidersHorizontal size={16} /></button>
      </WorkspaceTypes>
      <WorkspaceScope label="剪贴板搜索范围" onRefresh={() => setRefreshVersion(value => value + 1)} filters={
        <form key={query} onSubmit={event => {event.preventDefault(); const form = new FormData(event.currentTarget); setQuery(updateSearchFields(query, {tag: String(form.get('tag') ?? ''), note: String(form.get('note') ?? ''), from: String(form.get('from') ?? ''), to: String(form.get('to') ?? '')})); event.currentTarget.closest('details')!.open = false;}}>
          <label>标签<input name="tag" defaultValue={searchFields(query).tag ?? ''} /></label>
          <label>备注<input name="note" defaultValue={searchFields(query).note ?? ''} /></label>
          <label>记录起始日期<input name="from" type="date" defaultValue={searchFields(query).from ?? ''} /></label>
          <label>记录结束日期<input name="to" type="date" defaultValue={searchFields(query).to ?? ''} /></label>
          <div className="workspace-filter-actions"><button type="button" onClick={() => {setQuery(updateSearchFields(query, {app: '', tag: '', note: '', from: '', to: ''})); setFavoriteOnly(false);}}>重置</button><button type="submit">应用筛选</button></div>
        </form>
      }>
        <form className="workspace-source-form" key={query} onSubmit={event => {event.preventDefault(); setQuery(updateSearchFields(query, {app: String(new FormData(event.currentTarget).get('app') ?? '')}));}}><input name="app" aria-label="剪贴板来源应用" placeholder="全部来源 · 输入应用名称" defaultValue={searchFields(query).app ?? ''} onBlur={event => {if (event.target.value !== (searchFields(query).app ?? '')) setQuery(updateSearchFields(query, {app: event.target.value}));}} /></form>
        <button className={favoriteOnly ? 'workspace-favorite active' : 'workspace-favorite'} aria-label="仅收藏" aria-pressed={favoriteOnly} onClick={() => setFavoriteOnly(value => !value)}><Heart size={16} />收藏</button>
      </WorkspaceScope>

      {navConfigOpen && (
        <div className="nav-config-overlay" onClick={() => setNavConfigOpen(false)}>
          <div className="nav-config-panel" onClick={(e) => e.stopPropagation()}>
            <div className="nav-config-header">
              <h2>导航过滤器设置</h2>
              <button
                className="icon-button"
                title="关闭"
                aria-label="关闭导航过滤器设置"
                onClick={() => setNavConfigOpen(false)}
              >
                <X size={16} />
              </button>
            </div>
            <p className="nav-config-hint">拖动调整顺序，取消勾选隐藏（全部不可隐藏）</p>
            <div className="nav-config-list">
              {[
                { key: 'all', label: '全部' },
                { key: 'favorites', label: '收藏' },
                { key: 'text', label: '文本' },
                { key: 'image', label: '图片' },
                { key: 'files', label: '文件' },
              ]
                .filter((f) => navFiltersConfig.visible.includes(f.key))
                .sort((a, b) => navFiltersConfig.visible.indexOf(a.key) - navFiltersConfig.visible.indexOf(b.key))
                .map((filter) => {
                  const isVisible = navFiltersConfig.visible.includes(filter.key);
                  const isAll = filter.key === 'all';
                  return (
                    <div
                      key={filter.key}
                      className={`nav-config-item ${draggingFilterKey === filter.key ? 'dragging' : ''}`}
                      draggable={!isAll}
                      onDragStart={(e) => {
                        if (!isAll) {
                          setDraggingFilterKey(filter.key);
                          e.dataTransfer.effectAllowed = 'move';
                          e.dataTransfer.setData('text/plain', filter.key);
                        } else {
                          e.preventDefault();
                        }
                      }}
                      onDragOver={(e) => {
                        if (draggingFilterKey && draggingFilterKey !== filter.key) {
                          e.preventDefault();
                          e.dataTransfer.dropEffect = 'move';
                        }
                      }}
                      onDrop={(e) => {
                        e.preventDefault();
                        if (draggingFilterKey && draggingFilterKey !== filter.key) {
                          void handleNavFilterReorder(filter.key);
                        }
                      }}
                      onDragEnd={() => setDraggingFilterKey(null)}
                    >
                      <span className={`drag-handle ${isAll ? 'disabled' : ''}`} aria-hidden="true">
                        <GripVertical size={16} />
                      </span>
                      <label>
                        <input
                          type="checkbox"
                          checked={isVisible}
                          disabled={isAll}
                          onChange={(e) => void handleNavFilterToggle(filter.key, e.target.checked)}
                        />
                        <span style={{ opacity: isAll ? 0.6 : 1 }}>{filter.label}</span>
                      </label>
                    </div>
                  );
                })}
              {[
                { key: 'all', label: '全部' },
                { key: 'favorites', label: '收藏' },
                { key: 'text', label: '文本' },
                { key: 'image', label: '图片' },
                { key: 'files', label: '文件' },
              ]
                .filter((f) => !navFiltersConfig.visible.includes(f.key))
                .map((filter) => (
                  <div key={filter.key} className="nav-config-item not-draggable">
                    <span className="drag-handle" style={{ opacity: 0.3 }} aria-hidden="true">
                      <GripVertical size={16} />
                    </span>
                    <label>
                      <input
                        type="checkbox"
                        checked={false}
                        onChange={(e) => void handleNavFilterToggle(filter.key, e.target.checked)}
                      />
                      <span style={{ opacity: 0.5 }}>{filter.label}</span>
                    </label>
                  </div>
                ))}
            </div>
          </div>
        </div>
      )}

      {contextMenu && (
        <div
          className="context-menu"
          style={{ left: contextMenu.x, top: contextMenu.y }}
          onClick={(e) => e.stopPropagation()}
        >
          <button onClick={async () => {
            await copySelectedItem();
            setContextMenu(null);
          }}>
            <Copy size={15} />
            复制
          </button>
          <button onClick={async () => {
            await pasteAndHideItem(contextMenu.item);
            setContextMenu(null);
          }}>
            <Pin size={15} />
            粘贴
          </button>
          {contextMenu.item.type === 'html' ? (
            <button onClick={async () => {
              await pasteAndHideItem(contextMenu.item, true);
              setContextMenu(null);
            }}>
              <FileText size={15} />
              以纯文本粘贴
            </button>
          ) : null}
          <button onClick={async () => {
            await toggleFavorite(contextMenu.item.id);
            setContextMenu(null);
          }}>
            <Heart size={15} fill={contextMenu.item.favorite ? 'currentColor' : 'none'} />
            {contextMenu.item.favorite ? '取消收藏' : '收藏'}
          </button>
          <button onClick={async () => {
            await togglePin(contextMenu.item.id);
            setContextMenu(null);
          }}>
            <Pin size={15} fill={contextMenu.item.pinned ? 'currentColor' : 'none'} />
            {contextMenu.item.pinned ? '取消置顶' : '置顶'}
          </button>
          <div className="context-menu-divider" />
          <button className="danger" onClick={async () => {
            await deleteItem(contextMenu.item.id);
            setContextMenu(null);
          }}>
            <Trash2 size={15} />
            删除
          </button>
        </div>
      )}

      {selectedIds.size > 0 && (
        <div className="batch-action-bar">
          <div className="batch-info">
            <span className="batch-count">已选择 {selectedIds.size} 项</span>
            <button className="text-button" onClick={selectAll}>全选 ({visibleItems.length})</button>
            <button className="text-button" onClick={clearSelection}>取消选择</button>
          </div>
          <div className="batch-controls">
            <div className="delimiter-selector">
              <label htmlFor="delimiter-select">分隔符:</label>
              <select
                id="delimiter-select"
                value={delimiter}
                onChange={(e) => setDelimiter(e.target.value)}
              >
                <option value={'\n'}>\n (换行)</option>
                <option value=" ">空格</option>
                <option value=",">逗号 (,)</option>
                <option value={'\n\n'}>\n\n (双换行)</option>
                <option value="|">| (竖线)</option>
                <option value="custom">自定义...</option>
              </select>
              {delimiter === 'custom' && (
                <input
                  className="custom-delimiter-input"
                  value={customDelimiter}
                  onChange={(e) => setCustomDelimiter(e.target.value)}
                  placeholder="分隔符"
                />
              )}
            </div>
            <button className="batch-btn" onClick={()=>setFeaturesOpen(true)} title="标签、备注与顺序粘贴">效率操作</button>
            <button className="batch-btn primary" onClick={() => void handleBatchPaste()} title="按拼接分隔符组合粘贴所选项目">
              <Copy size={14} /> 拼接粘贴
            </button>
            <button className="batch-btn" onClick={() => void handleBatchFavorite(true)} title="将选中的项目加入收藏">
              <Heart size={14} /> 批量收藏
            </button>
            <button className="batch-btn" onClick={() => void handleBatchFavorite(false)} title="取消选中项目的收藏">
              <Heart size={14} fill="currentColor" /> 取消收藏
            </button>
            <button className="batch-btn danger" onClick={() => void handleBatchDelete()} title="删除选中的所有记录">
              <Trash2 size={14} /> 批量删除
            </button>
          </div>
        </div>
      )}

      <WorkspaceResultsToolbar information={loadingMoreHistory ? '正在加载…' : '剪贴板记录'} sort={<select aria-label="剪贴板排序" value="manual" onChange={() => {}}><option value="manual">默认 / 手动顺序</option></select>} density={density} onDensityChange={value => {setDensity(value); if (historyListRef.current) historyListRef.current.scrollTop = 0; setScrollTop(0);}} preview={previewEnabled} onPreviewChange={value => {setPreviewEnabled(value); if (backendAvailable) void getSettings().then(settings => updateSettings({...settings, preview_enabled: value})).catch(error => setStatusMessage(getErrorMessage(error, '预览设置保存失败')));}}>
        <button className={manageRows ? 'active' : ''} aria-pressed={manageRows} onClick={() => setManageRows(value => !value)}>管理</button>
      </WorkspaceResultsToolbar>
      <WorkspaceSplitPane className="content-grid" preview={previewEnabled} ratio={previewPaneWidth} onRatioChange={setPreviewPaneWidth} label="调整剪贴板预览宽度" details={selectedItem && windowVisible ? <WorkspaceDetails className="detail-pane" title={<span className="detail-record-name" title={maskPreview(getVisualPreview(selectedItem),featureOptions.mask_previews)}>{maskPreview(getVisualPreview(selectedItem),featureOptions.mask_previews)}</span>} type={getTypeLabel(selectedItem.type)} metadata={<span role="status">{selectedDetailLoadStatus.loading ? '正在加载完整内容…' : selectedDetailLoadStatus.error ?? [selectedItem.source, formatTime(selectedItem.updatedAt), selectedItem.size].filter(Boolean).join(' · ')}</span>} information={
            <details className="workspace-information"><summary>详细信息</summary><dl><dt>类型</dt><dd>{getTypeLabel(selectedItem.type)}</dd><dt>来源应用</dt><dd>{selectedItem.source || '未知'}</dd><dt>记录时间</dt><dd>{new Date(selectedItem.updatedAt).toLocaleString()}</dd><dt>大小</dt><dd>{selectedItem.size}</dd></dl></details>
          } actions={<WorkspaceActionBar className="detail-actions" primary={<button className="primary-action" onClick={() => void pasteSelectedItem()}><ClipboardPaste size={16} />粘贴</button>} copy={<button onClick={() => void copySelectedItem()}><Copy size={16} />仅复制</button>} more={<>
            <button onClick={() => void togglePin(selectedItem.id)}><Pin size={16} />{selectedItem.pinned ? '取消置顶' : '置顶'}</button><button onClick={() => void toggleFavorite(selectedItem.id)}><Heart size={16} />{selectedItem.favorite ? '取消收藏' : '收藏'}</button><button onClick={() => setFeaturesOpen(true)}>编辑、标签与贴屏</button><button className="danger" onClick={() => void deleteItem(selectedItem.id)}><Trash2 size={16} />删除当前记录</button>
          </>} />}>
            {selectedItem.type === 'image' && detailImagePath ? <div className="image-preview"><ImagePreview url={convertFileSrc(detailImagePath)} title={getVisualPreview(selectedItem)} /></div> : <TextPreview key={selectedItem.id} className={selectedDetailLoadStatus.loading ? 'detail-content is-loading' : 'detail-content'} content={maskPreview(detailDisplayContent,featureOptions.mask_previews)} loading={selectedDetailLoadStatus.loading} />}
          </WorkspaceDetails> : <aside className="workspace-details detail-pane"><WorkspaceState title="选择一条记录"><p>选中后可预览并快速粘贴</p></WorkspaceState></aside>}>
        <div className={manageRows || selectedIds.size > 0 ? 'workspace-results-panel is-managing' : 'workspace-results-panel'}>
        <div
          ref={historyListRef}
          className="history-list"
          onScroll={(event) => handleHistoryScroll(event.currentTarget)}
        >
          <div className="history-spacer" style={{ height: totalHeight }}>
            <div style={{ transform: `translateY(${virtualWindow.offsetTop}px)` }}>
          {virtualItems.map((item, idx) => {
            const actualIndex = virtualWindow.startIndex + idx;
            const itemHeight = itemHeights[actualIndex];
            const isDraggingDisabled = false;
            const hasImageListPath = item.type === 'image' && Boolean(item.thumbnailPath ?? item.contentPath);
            return (
            <div
              key={item.id}
              role="button"
              tabIndex={0}
              aria-label={`粘贴记录：${maskPreview(getVisualPreview(item),featureOptions.mask_previews)}`}
              aria-current={selectedItem?.id === item.id ? 'true' : undefined}
              onFocus={(event) => {if (event.target === event.currentTarget) setSelectedId(item.id);}}
              onKeyDown={(event) => {if (event.target === event.currentTarget && event.key === ' ') {event.preventDefault(); event.currentTarget.click();}}}
              className={[
                selectedIds.has(item.id)
                  ? 'history-item selected is-multi-selected'
                  : selectedItem?.id === item.id
                    ? 'history-item selected'
                    : 'history-item',
                'workspace-row',
                draggingId === item.id ? 'dragging' : '',
                item.type === 'image' ? 'image-row' : '',
                selectedItem?.id === item.id ? 'current-preview' : '',
              ].join(' ')}
              style={{ height: itemHeight, minHeight: itemHeight }}
              draggable={!isDraggingDisabled}
              onDragStart={(e) => {
                if (!isDraggingDisabled) {
                  setDraggingId(item.id);
                  // Add visual feedback
                  e.dataTransfer.effectAllowed = 'move';
                  e.dataTransfer.setData('text/plain', item.id);
                }
              }}
              onDragOver={(event) => {
                if (!isDraggingDisabled) {
                  event.preventDefault();
                  event.dataTransfer.dropEffect = 'move';
                }
              }}
              onDrop={(event) => {
                if (!isDraggingDisabled) {
                  event.preventDefault();
                  void handleDropItem(item.id);
                }
              }}
              onDragEnd={() => setDraggingId(null)}
              onClick={(e) => {
                // Only trigger click if not dragging
                if (draggingId) return;
                if (e.ctrlKey || e.metaKey) {
                  toggleSelect(item.id);
                } else if (e.shiftKey) {
                  selectRange(item.id);
                } else if (selectedIds.size > 0) {
                  toggleSelect(item.id);
                } else {
                  void pasteListItem(item);
                }
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                e.stopPropagation();
                if (!selectedIds.has(item.id)) {
                  setSelectedId(item.id);
                }
                setContextMenu({ x: e.clientX, y: e.clientY, item });
              }}
            >
              <WorkspaceRowContent management={<>              <input
                type="checkbox"
                className="item-checkbox"
                aria-label={`选择记录：${maskPreview(getVisualPreview(item),featureOptions.mask_previews)}`}
                checked={selectedIds.has(item.id)}
                onChange={(e) => {
                  e.stopPropagation();
                  toggleSelect(item.id);
                }}
                onClick={(e) => e.stopPropagation()}
              />
              <span className="drag-handle-icon">
                <GripVertical size={16} />
              </span>
</>} icon={<span className={hasImageListPath ? 'type-icon image-thumb' : 'type-icon'}>
                {item.type === 'image' ? (
                  <HistoryListImage
                    thumbnailPath={item.thumbnailPath}
                    contentPath={item.contentPath}
                  />
                ) : (
                  iconForType(item.type)
                )}
              </span>} title={<span className="item-preview-line"><span className="item-preview">{maskPreview(getVisualPreview(item),featureOptions.mask_previews)}</span>
                {item.tags?.slice(0,3).map(tag=><span key={tag.id} className="history-tag" style={{color:tag.color}} title={tag.name}>{tag.name}</span>)}
                {item.notePreview&&<span className="history-note" title={maskPreview(item.notePreview,featureOptions.mask_previews)}>备注</span>}</span>} metadata={<span className="item-meta" title={[item.source, formatTime(item.updatedAt), item.size].filter(Boolean).join(' · ')}>
                  {[item.source, formatTime(item.updatedAt), item.size].filter(Boolean).join(' · ')}
                </span>} trailing={<span className="item-indicators">
                {visibleItems.findIndex(row=>row.id===item.id)<9&&<kbd className="quick-paste-hint">Ctrl+{visibleItems.findIndex(row=>row.id===item.id)+1}</kbd>}
                {previewEnabled && <button className="item-preview-button" aria-label={`预览记录：${maskPreview(getVisualPreview(item),featureOptions.mask_previews)}`} title="仅预览，不粘贴" onClick={(event) => {event.stopPropagation(); setSelectedId(item.id);}}><Eye size={15} /></button>}
                {item.pinned ? <Pin className="pinned-icon" size={15} fill="currentColor" /> : null}
                {item.favorite ? <Heart className="favorite" size={15} fill="currentColor" /> : null}
              </span>} />
            </div>
          );
          })}
            </div>
          </div>
          {visibleItems.length === 0 ? (
            <WorkspaceState title="没有匹配的剪贴板记录"><p>尝试调整关键词或筛选条件</p><button onClick={() => setRefreshVersion(value => value + 1)}>重新加载</button></WorkspaceState>
          ) : null}
        </div>


        </div>
      </WorkspaceSplitPane>
      <WorkspaceStatusBar message={capacityStatus.blocked ? capacityStatus.message : statusMessage} progress={<><span>已加载 {visibleItems.length} 条{nextHistoryCursor ? ' · 可继续加载' : ''}</span><span className="workspace-interaction-hint">单击粘贴 · 眼睛图标预览</span></>} />
    </main>
  );
}
