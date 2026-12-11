import {useEffect, useRef, useState} from 'react';
import {getDocument, GlobalWorkerOptions, type PDFDocumentProxy, type RenderTask} from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';

GlobalWorkerOptions.workerSrc = workerUrl;
export default function PdfPreview({url}: {url: string}) {
  const [document, setDocument] = useState<PDFDocumentProxy | null>(null);
  const [page, setPage] = useState(1);
  const [zoom, setZoom] = useState(1);
  const [error, setError] = useState('');
  const canvas = useRef<HTMLCanvasElement>(null);
  const container = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(320);
  useEffect(() => {
    const target = container.current;
    if (!target) return;
    const observer = new ResizeObserver(() => setWidth(Math.max(1, target.clientWidth)));
    observer.observe(target); return () => observer.disconnect();
  }, []);
  useEffect(() => {
    let ignore = false;
    setDocument(null); setPage(1); setError('');
    const task = getDocument({url, cMapUrl: '/pdfjs/cmaps/', cMapPacked: true, standardFontDataUrl: '/pdfjs/standard_fonts/', isEvalSupported: false});
    task.promise.then(pdf => {if (!ignore) setDocument(pdf);}).catch(e => {if (!ignore) setError(`PDF 无法预览：${String(e?.message ?? e)}`);});
    return () => {ignore = true; void task.destroy();};
  }, [url]);
  useEffect(() => {
    if (!document || !canvas.current) return;
    let ignore = false; let render: RenderTask | undefined;
    const target = canvas.current;
    document.getPage(page).then(pdfPage => {
      if (ignore) return;
      const natural = pdfPage.getViewport({scale: 1});
      const viewport = pdfPage.getViewport({scale: Math.min(width, 1000) / natural.width * zoom});
      target.width = Math.ceil(viewport.width); target.height = Math.ceil(viewport.height);
      const context = target.getContext('2d');
      if (!context) return;
      render = pdfPage.render({canvasContext: context, viewport});
      void render.promise.catch(e => {if (!ignore && e.name !== 'RenderingCancelledException') setError(String(e.message));});
    }).catch(e => {if (!ignore) setError(String(e.message));});
    return () => {ignore = true; render?.cancel();};
  }, [document, page, zoom, width]);
  return <div className="file-pdf" ref={container}>
    <div className="file-preview-controls">
      <button disabled={!document || page <= 1} onClick={() => setPage(p => p - 1)}>上一页</button>
      <span>{document ? `${page} / ${document.numPages}` : '正在读取 PDF…'}</span>
      <button disabled={!document || page >= document.numPages} onClick={() => setPage(p => p + 1)}>下一页</button>
      <select aria-label="PDF 缩放" value={zoom} onChange={e => setZoom(Number(e.target.value))}>
        <option value={0.75}>75%</option><option value={1}>100%</option><option value={1.5}>150%</option><option value={2}>200%</option>
      </select>
    </div>
    {error ? <p role="alert" className="file-error">{error}</p> : <canvas ref={canvas} aria-label={`PDF 第 ${page} 页`} />}
  </div>;
}
