import {useEffect, useRef, useState} from 'react';
import {Maximize2} from 'lucide-react';
import {pdfCanvasSize, previewScale, type PreviewZoom} from '../lib/preview-model';
import PreviewDialog from './PreviewDialog';

export default function ImagePreview({url, title = '图片预览'}: {url: string; title?: string}) {
  const [zoom, setZoom] = useState<PreviewZoom>('fit');
  const [expanded, setExpanded] = useState(false);
  const [naturalWidth, setNaturalWidth] = useState(0);
  const [failed, setFailed] = useState(false);
  const [bitmapUnsupported, setBitmapUnsupported] = useState(false);
  const [width, setWidth] = useState(320);
  const [deviceRatio, setDeviceRatio] = useState(window.devicePixelRatio || 1);
  const canvas = useRef<HTMLCanvasElement>(null);
  const bounded = zoom === 'fit' && !expanded && !bitmapUnsupported;
  const scroll = useRef<HTMLDivElement>(null);
  const expandButton = useRef<HTMLButtonElement>(null);
  const wasExpanded = useRef(false);
  useEffect(() => {setZoom('fit'); setFailed(false); setBitmapUnsupported(false); setNaturalWidth(0);}, [url]);
  useEffect(() => {
    const update = () => setDeviceRatio(window.devicePixelRatio || 1);
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);
  useEffect(() => {
    const target = scroll.current;
    if (!target) return;
    const observer = new ResizeObserver(() => setWidth(Math.max(1, target.clientWidth)));
    observer.observe(target);
    if (!expanded && wasExpanded.current) expandButton.current?.focus();
    wasExpanded.current = expanded;
    return () => observer.disconnect();
  }, [expanded]);
  useEffect(() => {
    if (!bounded || !canvas.current) return;
    const target = canvas.current;
    const controller = new AbortController();
    let disposed = false;
    // Debounce resizing so dragging the divider does not decode every frame.
    const timer = window.setTimeout(() => {
      void (async () => {
        let bitmap: ImageBitmap | undefined;
        try {
          const response = await fetch(url, {signal: controller.signal, cache: 'no-store'});
          if (!response.ok) throw new Error('Image request failed');
          const blob = await response.blob();
          if (disposed) return;
          bitmap = await createImageBitmap(blob, {resizeWidth: Math.min(8192, Math.max(1, Math.ceil(width * deviceRatio))), resizeQuality: 'high'});
          if (disposed) return;
          const cssHeight = width * bitmap.height / bitmap.width;
          const backing = pdfCanvasSize(width, cssHeight, deviceRatio);
          target.width = backing.width; target.height = backing.height;
          target.style.width = `${width}px`; target.style.height = `${cssHeight}px`;
          const context = target.getContext('2d');
          if (!context) throw new Error('Canvas unavailable');
          context.drawImage(bitmap, 0, 0, target.width, target.height);
          target.dataset.ready = 'true';
        } catch {
          if (!disposed) setBitmapUnsupported(true);
        } finally {bitmap?.close();}
      })();
    }, 100);
    return () => {
      disposed = true; controller.abort(); window.clearTimeout(timer);
      target.width = 0; target.height = 0; delete target.dataset.ready;
    };
  }, [url, width, deviceRatio, bounded]);
  const frame = <div className="media-preview image-media-preview">
    <div className="file-preview-controls"><select aria-label="图片缩放" value={zoom} onChange={event => setZoom(event.target.value as PreviewZoom)}>
      <option value="fit">适合宽度</option><option value="actual">实际尺寸（100%）</option><option value="0.75">75%</option><option value="1.5">150%</option><option value="2">200%</option><option value="3">300%</option>
    </select>{!expanded && <button className="preview-icon-button" aria-label="放大查看" title="放大查看" ref={expandButton} onClick={() => setExpanded(true)}><Maximize2 size={16} /></button>}</div>
    <div className="file-media-scroll image-media-scroll" ref={scroll}>{failed ? <p role="alert" className="file-error">图片无法读取，请使用默认程序打开。</p> : bounded ? <canvas ref={canvas} role="img" aria-label={title} /> : <img src={url} alt={title} style={{width: naturalWidth ? naturalWidth * previewScale(zoom, width, naturalWidth) : '100%', maxWidth: 'none'}} onLoad={event => setNaturalWidth(event.currentTarget.naturalWidth)} onError={() => setFailed(true)} />}</div>
  </div>;
  return expanded ? <PreviewDialog title={title} onClose={() => setExpanded(false)}>{frame}</PreviewDialog> : frame;
}
