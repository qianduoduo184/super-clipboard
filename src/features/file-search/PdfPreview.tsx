import {useEffect, useRef, useState} from 'react';
import {getDocument, GlobalWorkerOptions, type PDFDocumentProxy, type RenderTask} from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import {ChevronLeft, ChevronRight, Maximize2} from 'lucide-react';
import {pdfCanvasSize, previewScale, type PreviewZoom} from '../../lib/preview-model';
import PreviewDialog from '../../components/PreviewDialog';

GlobalWorkerOptions.workerSrc = workerUrl;
export default function PdfPreview({url}: {url: string}) {
  const [document, setDocument] = useState<PDFDocumentProxy | null>(null);
  const [page, setPage] = useState(1);
  const [zoom, setZoom] = useState<PreviewZoom>('fit');
  const [expanded, setExpanded] = useState(false);
  const [deviceRatio, setDeviceRatio] = useState(window.devicePixelRatio || 1);
  const [error, setError] = useState('');
  const canvas = useRef<HTMLCanvasElement>(null);
  const container = useRef<HTMLDivElement>(null);
  const expandButton = useRef<HTMLButtonElement>(null);
  const wasExpanded = useRef(false);
  const [width, setWidth] = useState(320);
  useEffect(() => {
    const target = container.current;
    if (!target) return;
    const observer = new ResizeObserver(() => setWidth(Math.max(1, target.clientWidth)));
    observer.observe(target);
    if (!expanded && wasExpanded.current) expandButton.current?.focus();
    wasExpanded.current = expanded;
    return () => observer.disconnect();
  }, [expanded]);
  useEffect(() => {
    const update = () => setDeviceRatio(window.devicePixelRatio || 1);
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);
  useEffect(() => {
    let ignore = false;
    setDocument(null); setPage(1); setZoom('fit'); setError('');
    const task = getDocument({url, cMapUrl: '/pdfjs/cmaps/', cMapPacked: true, standardFontDataUrl: '/pdfjs/standard_fonts/', isEvalSupported: false});
    task.promise.then(pdf => {if (!ignore) setDocument(pdf);}).catch(e => {if (!ignore) setError(`PDF 无法预览：${String(e?.message ?? e)}`);});
    return () => {ignore = true; void task.destroy().catch(() => {});};
  }, [url]);
  useEffect(() => {
    if (!document || !canvas.current) return;
    let ignore = false; let render: RenderTask | undefined;
    const target = canvas.current;
    target.dataset.renderedPage = '';
    document.getPage(page).then(pdfPage => {
      if (ignore) {pdfPage.cleanup(); return;}
      const natural = pdfPage.getViewport({scale: 1});
      const viewport = pdfPage.getViewport({scale: previewScale(zoom, width, natural.width)});
      const backing = pdfCanvasSize(viewport.width, viewport.height, deviceRatio);
      target.width = backing.width; target.height = backing.height;
      target.style.width = `${viewport.width}px`; target.style.height = `${viewport.height}px`;
      const context = target.getContext('2d');
      if (!context) return;
      render = pdfPage.render({canvasContext: context, viewport, transform: [backing.ratio, 0, 0, backing.ratio, 0, 0]});
      void render.promise.then(() => {if (!ignore) target.dataset.renderedPage = String(page);}).catch(e => {if (!ignore && e.name !== 'RenderingCancelledException') setError(String(e.message));}).finally(() => pdfPage.cleanup());
    }).catch(e => {if (!ignore) setError(String(e.message));});
    return () => {ignore = true; render?.cancel(); target.width = 0; target.height = 0;};
  }, [document, page, zoom, width, deviceRatio, expanded]);
  const frame = <div className="file-pdf">
    <div className="file-preview-controls pdf-controls">
      <button className="preview-icon-button" aria-label="上一页" title="PDF 上一页" disabled={!document || page <= 1} onClick={() => setPage(p => p - 1)}><ChevronLeft size={16} /></button>
      <span>{document ? `${page} / ${document.numPages}` : '读取中…'}</span>
      <button className="preview-icon-button" aria-label="下一页" title="PDF 下一页" disabled={!document || page >= document.numPages} onClick={() => setPage(p => p + 1)}><ChevronRight size={16} /></button>
      <select aria-label="PDF 缩放" value={zoom} onChange={e => setZoom(e.target.value as PreviewZoom)}>
        <option value="fit">适合宽度</option><option value="actual">实际尺寸（100%）</option><option value="0.75">75%</option><option value="1.5">150%</option><option value="2">200%</option><option value="3">300%</option>
      </select>
      {!expanded && <button className="preview-icon-button" aria-label="放大查看" title="放大查看" ref={expandButton} onClick={() => setExpanded(true)}><Maximize2 size={16} /></button>}
    </div>
    <div className="file-media-scroll" ref={container}>{error ? <p role="alert" className="file-error">{error}</p> : <canvas ref={canvas} aria-label={`PDF 第 ${page} 页`} />}</div>
  </div>;
  return expanded ? <PreviewDialog title="PDF 放大预览" onClose={() => setExpanded(false)}>{frame}</PreviewDialog> : frame;
}
