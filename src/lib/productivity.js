export function numberPasteIndex(event) {
  return event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey && /^[1-9]$/.test(event.key) ? Number(event.key)-1 : null;
}
export function structuredQuery(query,filters) {
  return [query,...Object.entries(filters).filter(([,value])=>value.trim()).map(([key,value])=>`${key}:"${value.replaceAll('"','')}"`)].filter(Boolean).join(' ');
}
export function maskPreview(value,enabled) {
  if (!enabled) return value;
  return value.replace(/\b(password|passwd|token|secret|api[_-]?key)\s*[:=]\s*\S+/gi,'$1=••••')
    .replace(/[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}/gi,'••••@••••')
    .replace(/\b(?:\d[ -]?){13,19}\b/g,'••••');
}
export function windowLifecycle(visible,idleMs) {return visible?'active':idleMs>=30000?'reclaim':'hidden';}
export function contentActions(content) {
  const text=content.trim();if (!text || text.length>1000000) return [];
  const actions=[];
  try {const url=new URL(text);if (['http:','https:'].includes(url.protocol)) {
    actions.push({kind:'open-url',label:'打开链接',value:url.href});
    for (const key of [...url.searchParams.keys()]) if (/^(utm_|fbclid$|gclid$|msclkid$)/i.test(key)) url.searchParams.delete(key);
    if (url.href!==text) actions.push({kind:'clean-url',label:'移除追踪参数',value:url.href});
  }} catch { /* not a URL */ }
  try {if (/^[\[{]/.test(text)) {const value=JSON.parse(text);actions.push({kind:'json',label:'格式化 JSON',value:JSON.stringify(value,null,2)});}} catch { /* invalid JSON stays editable */ }
  if (/^#[0-9a-f]{3}(?:[0-9a-f]{3})?(?:[0-9a-f]{2})?$/i.test(text) || /^rgba?\([\d\s,.%]+\)$/.test(text)) actions.push({kind:'color',label:'颜色预览',value:text});
  if (/^\d{10}$|^\d{13}$/.test(text)) {const date=new Date(Number(text)*(text.length===10?1000:1));if (Number.isFinite(date.getTime())) actions.push({kind:'timestamp',label:'转换时间戳',value:date.toISOString()});}
  if (/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*$/.test(text)) {
    try {const part=text.split('.')[1].replaceAll('-','+').replaceAll('_','/');const binary=atob(part.padEnd(Math.ceil(part.length/4)*4,'='));
      const value=JSON.parse(new TextDecoder().decode(Uint8Array.from(binary,c=>c.charCodeAt(0))));actions.push({kind:'jwt',label:'JWT 内容（未验证签名）',value:JSON.stringify(value,null,2)});
    } catch { /* malformed token */ }
  }
  if (/\b(function|const|let|class|import|def|SELECT|fn|use)\b/.test(text)&&/[{}();\n]/.test(text)) actions.push({kind:'code',label:'代码预览',value:text});
  if (new TextEncoder().encode(text).length<=2000) actions.push({kind:'qr',label:'生成二维码',value:text});
  return actions;
}
export function applyProductivityOptions(options={}) {
  if (typeof document==='undefined') return;
  document.documentElement.dataset.skin=['ocean','forest'].includes(options.skin)?options.skin:'default';
  document.documentElement.dataset.compact=String(Boolean(options.compact));
  document.documentElement.style.setProperty('--ui-scale',String(Math.min(1.4,Math.max(.8,options.scale??1))));
}
