import {useState} from 'react';
import {textPreviewPage} from '../lib/preview-model';

export default function TextPreview({content, className = 'file-text', loading = false}: {content: string; className?: string; loading?: boolean}) {
  const [page, setPage] = useState(0);
  const slice = textPreviewPage(content, page);
  return <div className="text-preview">
    {slice.pageCount > 1 && <div className="file-preview-controls text-preview-controls">
      <button disabled={slice.page === 0} onClick={() => setPage(slice.page - 1)}>上一段</button>
      <span>第 {slice.page + 1} / {slice.pageCount} 段 · 复制保留全文</span>
      <button disabled={slice.page + 1 >= slice.pageCount} onClick={() => setPage(slice.page + 1)}>下一段</button>
    </div>}
    <pre key={slice.page} className={className} aria-busy={loading}>{slice.text}</pre>
  </div>;
}
