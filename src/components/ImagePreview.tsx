import {useEffect, useRef, useState} from 'react';
import {Maximize2} from 'lucide-react';
import {previewScale, type PreviewZoom} from '../lib/preview-model';
import PreviewDialog from './PreviewDialog';

export default function ImagePreview({url, title = '图片预览'}: {url: string; title?: string}) {
  const [zoom, setZoom] = useState<PreviewZoom>('fit');
  const [expanded, setExpanded] = useState(false);
  const [naturalWidth, setNaturalWidth] = useState(0);
  const [failed, setFailed] = useState(false);
  const [width, setWidth] = useState(320);
  const scroll = useRef<HTMLDivElement>(null);
  const expandButton = useRef<HTMLButtonElement>(null);
  const wasExpanded = useRef(false);
  useEffect(() => {setZoom('fit'); setFailed(false); setNaturalWidth(0);}, [url]);
  useEffect(() => {
    const target = scroll.current;
    if (!target) return;
    const observer = new ResizeObserver(() => setWidth(Math.max(1, target.clientWidth)));
    observer.observe(target);
    if (!expanded && wasExpanded.current) expandButton.current?.focus();
    wasExpanded.current = expanded;
    return () => observer.disconnect();
  }, [expanded]);
  const frame = <div className="media-preview image-media-preview">
    <div className="file-preview-controls"><select aria-label="图片缩放" value={zoom} onChange={event => setZoom(event.target.value as PreviewZoom)}>
      <option value="fit">适合宽度</option><option value="actual">实际尺寸（100%）</option><option value="0.75">75%</option><option value="1.5">150%</option><option value="2">200%</option><option value="3">300%</option>
    </select>{!expanded && <button className="preview-icon-button" aria-label="放大查看" title="放大查看" ref={expandButton} onClick={() => setExpanded(true)}><Maximize2 size={16} /></button>}</div>
    <div className="file-media-scroll image-media-scroll" ref={scroll}>{failed ? <p role="alert" className="file-error">图片无法读取，请使用默认程序打开。</p> : <img src={url} alt={title} style={{width: naturalWidth ? naturalWidth * previewScale(zoom, width, naturalWidth) : '100%', maxWidth: 'none'}} onLoad={event => setNaturalWidth(event.currentTarget.naturalWidth)} onError={() => setFailed(true)} />}</div>
  </div>;
  return expanded ? <PreviewDialog title={title} onClose={() => setExpanded(false)}>{frame}</PreviewDialog> : frame;
}
