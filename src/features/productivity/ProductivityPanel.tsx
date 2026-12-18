import {useEffect,useRef,useState} from 'react';
import {isTauri} from '@tauri-apps/api/core';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {listen} from '@tauri-apps/api/event';
import QRCode from 'qrcode';
import {X} from 'lucide-react';
import SettingsTip from '../../components/SettingsTip';
import {applyProductivityOptions,contentActions,structuredQuery} from '../../lib/productivity';
import {getErrorMessage} from '../../lib/settings-model';
import * as api from '../history/api';
import {defaultOptions,type FeatureDashboard,type ProductivitySettings,type SyncRequest,type VaultEntry} from './types';
import type {ViewClipboardItem} from '../../lib/clipboard-adapter';
import {hideMainWindow, showMainWindow} from '../../lib/main-window';

const emptyDashboard:FeatureDashboard={tags:[],metadata:null,queue:{ids:[],completed:0,busy:false,cancelled:false,error:null},security:{configured:false,unlocked:false},options:defaultOptions};
function Tip({text}:{text:string}) {return <SettingsTip label="功能" text={text}/>;}
export default function ProductivityPanel({item,ids,onClose,onChanged,onQuery,onOptions,windowVisible}:{item:ViewClipboardItem|null;ids:string[];onClose:()=>void;onChanged:()=>void;onQuery:(query:string)=>void;onOptions:(options:ProductivitySettings)=>void;windowVisible:boolean}) {
  const [tab,setTab]=useState('item');const [dashboard,setDashboard]=useState(emptyDashboard);const [options,setOptions]=useState(defaultOptions);
  const panelRef=useRef<HTMLElement>(null);
  useEffect(()=>{panelRef.current?.querySelector<HTMLButtonElement>('button')?.focus();},[]);
  const [note,setNote]=useState('');const [tags,setTags]=useState<string[]>([]);const [text,setText]=useState('');const [editHash,setEditHash]=useState('');
  const [status,setStatus]=useState('');const [busy,setBusy]=useState(false);const [tagName,setTagName]=useState('');const [color,setColor]=useState('#6c63ff');
  const [editToken,setEditToken]=useState<string|null>(null);const [pass,setPass]=useState('');const [vault,setVault]=useState<VaultEntry[]>([]);const [vaultTitle,setVaultTitle]=useState('');const [vaultText,setVaultText]=useState('');
  const [actionResult,setActionResult]=useState('');const [qr,setQr]=useState('');const [filters,setFilters]=useState({app:'',tag:'',note:'',from:'',to:''});
  const [sensitiveTag,setSensitiveTag]=useState(false);
  const [sync,setSync]=useState<SyncRequest>({transport:'lan',endpoint:'',username:null,password:null,passphrase:'',topic:'super-clipboard'});
  const [offer,setOffer]=useState('');
  const selected=ids.length?ids:item?[item.id]:[];
  async function refresh() {
    if (!isTauri()) {setStatus('浏览器演示模式：原生操作需在桌面应用中使用');return;}
    const result=await api.getFeatureDashboard(item?.id??null);setDashboard(result);setOptions(result.options);setNote(result.metadata?.note??'');setTags(result.metadata?.tags.map(t=>t.id)??[]);
    if (item) {const detail=await api.getItemDetail(item.id);setText(detail?.content??'');setEditHash(detail?.hash??item.hash);}
  }
  useEffect(()=>{void refresh().catch(e=>setStatus(getErrorMessage(e,'加载失败')));},[item?.id]);
  useEffect(()=>{if (!isTauri()) return;let disposed=false;let unlisten:(()=>void)|undefined;
    void listen('security-locked',()=>{setVault([]);setVaultText('');setPass('');setDashboard(d=>({...d,security:{...d.security,unlocked:false}}));}).then(fn=>{if(disposed) fn();else unlisten=fn;});
    const timer=windowVisible?window.setInterval(()=>{void api.getFeatureDashboard(item?.id??null).then(d=>{if(disposed)return;setDashboard(current=>({...current,queue:d.queue,security:d.security}));if (!d.security.unlocked) {setVault([]);setVaultText('');}}).catch(()=>{});},15000):undefined;
    return()=>{disposed=true;unlisten?.();window.clearInterval(timer);};
  },[item?.id,windowVisible]);
  async function run(task:()=>Promise<unknown>,message='已完成',reload=true) {
    if (busy) return;setBusy(true);setStatus('正在处理…');
    try {await task();setStatus(message);onChanged();if(reload) await refresh();}catch(e){setStatus(getErrorMessage(e,'操作失败'));}finally{setBusy(false);}
  }
  async function saveOptions() {await run(async()=>{const current=await api.getSettings();await api.updateSettings({...current,productivity:options});applyProductivityOptions(options);onOptions(options);},'设置已保存');}
  async function nextQueue() {await run(async()=>{await hideMainWindow();const q=await api.pasteQueueNext();setDashboard(d=>({...d,queue:q}));if(q.error) {await showMainWindow();await getCurrentWindow().setFocus();throw new Error(q.error);}},'已粘贴队列当前项',false);}
  const meta=dashboard.metadata;const actions=contentActions(text);
  return <div className="feature-backdrop" onKeyDown={e=>{if(e.key==='Escape'){e.stopPropagation();onClose();}}}>
    <section ref={panelRef} className="feature-panel" role="dialog" aria-modal="true" aria-label="效率与隐私" onKeyDown={e=>{if(e.key==='Tab'){const nodes=Array.from(panelRef.current?.querySelectorAll<HTMLElement>('button:not(:disabled),input:not(:disabled),textarea,select,[tabindex="0"]')??[]);const first=nodes[0],last=nodes[nodes.length-1];if(e.shiftKey&&document.activeElement===first){e.preventDefault();last?.focus();}else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first?.focus();}}}}>
      <header className="feature-heading"><h2>效率与隐私</h2><button className="icon-button" onClick={onClose} title="关闭效率面板" aria-label="关闭效率面板"><X size={18}/></button></header>
      <nav className="feature-tabs" aria-label="效率功能">{[['item','条目'],['search','检索'],['security','安全'],['sync','同步'],['options','体验']].map(([key,label])=><button key={key} className={tab===key?'active':''} onClick={()=>setTab(key)}>{label}</button>)}</nav>
      <div className="feature-body" aria-busy={busy}>
      {tab==='item'&&<>
        <div className="feature-section"><h3>标签与备注 <Tip text="修改元数据保留原始内容；批量应用会替换所选条目的标签集合。敏感条目请使用安全页的字段加密。"/></h3>
          <p>{selected.length?`已选择 ${selected.length} 条`:'请先选择剪贴板记录'}</p>
          <div className="feature-tag-list">{dashboard.tags.map(tag=><label key={tag.id} style={{borderColor:tag.color}}><input type="checkbox" checked={tags.includes(tag.id)} onChange={e=>setTags(current=>e.target.checked?[...current,tag.id]:current.filter(id=>id!==tag.id))}/><span style={{color:tag.color}}>{tag.name}</span><button title={`删除标签 ${tag.name}`} onClick={()=>void run(()=>api.deleteTag(tag.id),'标签已删除')}>×</button></label>)}</div>
          <div className="feature-inline"><input aria-label="标签名称" placeholder="新标签" value={tagName} onChange={e=>setTagName(e.target.value)}/><input aria-label="标签颜色" type="color" value={color} onChange={e=>setColor(e.target.value)}/><label><input type="checkbox" checked={sensitiveTag} onChange={e=>setSensitiveTag(e.target.checked)}/>敏感标签</label><button disabled={busy||!tagName.trim()} onClick={()=>void run(async()=>{await api.saveTag({id:crypto.randomUUID(),name:tagName,color,sensitive:sensitiveTag});setTagName('');},'标签已创建')}>添加</button></div>
          <textarea aria-label="条目备注" placeholder="独立备注" value={note} onChange={e=>setNote(e.target.value)}/>
          <button disabled={busy||!selected.length||meta?.encrypted} onClick={()=>void run(()=>api.updateItemMetadata(selected,note,tags),'标签与备注已应用')}>应用到所选条目</button>
        </div>
        <div className="feature-section"><h3>顺序粘贴 <Tip text="按选择顺序逐条粘贴；每次在目标输入框重新唤起面板，再点击下一项。系统接受按键后推进，无法判断目标应用是否已插入内容。失败保留当前项。"/></h3>
          <div className="feature-inline"><button disabled={busy||!selected.length} onClick={()=>void run(async()=>{setDashboard(d=>({...d,queue:{...d.queue,ids:selected,completed:0}}));await api.startPasteQueue(selected);},'队列已建立')}>建立队列</button><button disabled={busy||dashboard.queue.cancelled||dashboard.queue.completed>=dashboard.queue.ids.length} onClick={()=>void nextQueue()}>{dashboard.queue.error?'重试当前项':'粘贴下一项'}</button><button disabled={busy} onClick={()=>void run(()=>api.cancelPasteQueue(),'队列已取消')}>取消队列</button></div>
          <progress max={Math.max(1,dashboard.queue.ids.length)} value={dashboard.queue.completed}/><span>{dashboard.queue.completed} / {dashboard.queue.ids.length}{dashboard.queue.cancelled?' · 已取消':''}</span>{dashboard.queue.error&&<p role="alert">{dashboard.queue.error}</p>}
        </div>
        {item&&<div className="feature-section"><h3>内容处理 <Tip text="处理结果保留在预览中，复制或保存需主动操作；JWT 解码不验证签名。"/></h3>
          <div className="feature-inline"><button disabled={busy||meta?.encrypted} onClick={()=>void run(()=>api.createSticker(item.id),'已创建独立贴屏窗口',false)}>贴屏参考</button>{item.type==='image'&&<><button disabled={busy} onClick={()=>void run(async()=>{setActionResult(await api.recognizeImage(item.id));},'OCR 已完成',false)}>提取图片文字</button><button disabled={busy} onClick={()=>void run(async()=>{setActionResult(await api.recognizeImage(item.id,true));},'OCR 已重新识别',false)}>重新识别</button></>}</div>
          {['text','html'].includes(item.type)&&!meta?.encrypted&&<>
            <textarea className="feature-editor" aria-label="编辑条目内容" spellCheck={false} value={text} onChange={e=>setText(e.target.value)}/>
            <div className="feature-inline"><button disabled={busy} onClick={()=>void run(()=>api.editItemText(item.id,editHash,text),'内容已保存')}>保存编辑</button><button disabled={busy||!!editToken} onClick={()=>void run(async()=>{setEditToken(await api.startExternalEdit(item.id));},'外部编辑器已打开，保存后回到此处回写',false)}>外部编辑</button>{editToken&&<><button disabled={busy} onClick={()=>void run(async()=>{await api.finishExternalEdit(editToken,true);setEditToken(null);},'编辑已回写')}>回写保存</button><button onClick={()=>void run(async()=>{await api.finishExternalEdit(editToken,false);setEditToken(null);},'编辑已取消',false)}>取消外部编辑</button></>}</div>
            <div className="feature-inline">{actions.map(action=><button key={action.kind} onClick={()=>void run(async()=>{setQr('');if(action.kind==='open-url') await api.openContentUrl(action.value);else if(action.kind==='qr') setQr(await QRCode.toDataURL(action.value,{width:256,margin:2}));else setActionResult(action.value);},'处理完成',false)}>{action.label}</button>)}</div>
            {actions.find(a=>a.kind==='color')&&<div className="feature-color" style={{backgroundColor:actions.find(a=>a.kind==='color')!.value}} aria-label="颜色预览"/>}
          </>}
          {(actionResult||meta?.ocr)&&<><textarea aria-label="处理结果" readOnly value={actionResult||meta?.ocr}/><button onClick={()=>void run(()=>navigator.clipboard.writeText(actionResult||meta?.ocr||''),'结果已复制',false)}>复制结果</button></>}{qr&&<img className="feature-qr" src={qr} alt="当前文本二维码"/>}
        </div>}
      </>}
      {tab==='search'&&<div className="feature-section"><h3>剪贴板结构化检索 <Tip text="支持 app:、tag:、note:、from:、to:，日期按 UTC 日界。进阶检索使用 py:拼音、fuzzy:子序列、re:正则；正则最长 256 字符，单条匹配内容最多 8192 字符。"/></h3>
        {Object.entries(filters).map(([key,value])=><label className="feature-field" key={key}><span>{{app:'来源应用',tag:'标签',note:'备注',from:'起始日期',to:'结束日期'}[key]}</span><input type={key==='from'||key==='to'?'date':'text'} value={value} onChange={e=>setFilters({...filters,[key]:e.target.value})}/></label>)}
        <button onClick={()=>{onQuery(structuredQuery('',filters));onClose();}}>应用筛选</button>
      </div>}
      {tab==='security'&&<>
        <div className="feature-section"><h3>字段加密 <Tip text="AES-256-GCM 加密文本、HTML 与文件路径的内容、预览和备注，移除明文索引及标签关联。图片暂不支持字段加密。不是全库加密；既有备份、空闲页及操作系统缓存可能保留此前明文。复制解密内容会进入系统剪贴板。"/></h3>
          <p>{dashboard.security.configured?(dashboard.security.unlocked?'已解锁':'已锁定'):'尚未设置加密口令'}</p>
          <input type="password" aria-label="加密口令" autoComplete="off" placeholder="至少 10 字符的口令" value={pass} onChange={e=>setPass(e.target.value)}/>
          <div className="feature-inline"><button disabled={busy||!pass} onClick={()=>void run(async()=>{await api.securityAction(dashboard.security.configured?'unlock':'configure',pass);setPass('');},'已解锁')}>{dashboard.security.configured?'解锁':'设置口令'}</button><button disabled={busy} onClick={()=>void run(async()=>{await api.securityAction('lock');setVault([]);setPass('');setVaultText('');},'已锁定')}>立即锁定</button>{item&&<><button disabled={busy||!dashboard.security.unlocked||meta?.encrypted} onClick={()=>void run(()=>api.securityAction('encrypt',null,item.id),'条目已加密')}>加密当前条目</button><button disabled={busy||!dashboard.security.unlocked||!meta?.encrypted} onClick={()=>void run(()=>api.securityAction('decrypt',null,item.id),'条目已解密')}>解密回历史</button><button disabled={busy||!dashboard.security.unlocked||!meta?.encrypted} onClick={()=>void run(()=>api.securityAction('copy',null,item.id),'解密内容已复制到系统剪贴板',false)}>解锁复制</button></>}</div>
        </div>
        <div className="feature-section"><h3>独立保险箱 <Tip text="与普通历史分库，条目标题和内容均为密文；自动锁定后清除界面内容。便携包包含密文及口令封装信息，旧 ZIP 历史备份不包含保险箱。"/></h3>
          <button disabled={busy||!dashboard.security.unlocked} onClick={()=>void run(async()=>setVault(await api.vaultAction('list')),'保险箱已加载',false)}>加载保险箱</button>
          <input aria-label="保险箱标题" placeholder="标题" value={vaultTitle} onChange={e=>setVaultTitle(e.target.value)}/><textarea aria-label="保险箱内容" placeholder="内容" value={vaultText} onChange={e=>setVaultText(e.target.value)}/>
          <button disabled={busy||!dashboard.security.unlocked||!vaultTitle} onClick={()=>void run(async()=>{setVault(await api.vaultAction('save',{id:crypto.randomUUID(),title:vaultTitle,content:vaultText}));setVaultTitle('');setVaultText('');},'已加密保存',false)}>保存到保险箱</button>
          {vault.map(entry=><details key={entry.id}><summary>{entry.title}</summary><pre>{entry.content}</pre><button disabled={busy||!dashboard.security.unlocked} onClick={()=>void run(()=>api.vaultAction('copy',null,entry.id),'保险箱内容已复制到系统剪贴板',false)}>复制</button><button onClick={()=>void run(async()=>setVault(await api.vaultAction('delete',null,entry.id)),'已删除',false)}>删除</button></details>)}
        </div>
      </>}
      {tab==='sync'&&<div className="feature-section"><h3>按需加密同步 <Tip text="当前传输文本、HTML、标签和备注；图片、文件路径、加密条目和保险箱不参与同步。设备快照与删除标记用共享口令端到端加密；离线设备稍后再次手动同步。同时间冲突按内容确定性取舍，已有重复内容跳过。网络凭据仅保留在当前面板内。"/></h3>
        <select aria-label="同步方式" value={sync.transport} onChange={e=>setSync({...sync,transport:e.target.value})}><option value="lan">局域网接收</option><option value="webdav">WebDAV</option><option value="mqtt">MQTT</option></select>
        <input aria-label="同步地址" placeholder={sync.transport==='lan'?'另一台设备的临时传输地址':sync.transport==='mqtt'?'mqtts://主机:8883':'https://服务器/WebDAV目录/'} value={sync.endpoint} onChange={e=>setSync({...sync,endpoint:e.target.value})}/>
        {sync.transport!=='lan'&&<><input aria-label="同步用户名" autoComplete="off" placeholder="用户名" value={sync.username??''} onChange={e=>setSync({...sync,username:e.target.value||null})}/><input type="password" autoComplete="off" aria-label="同步密码" placeholder="服务密码" value={sync.password??''} onChange={e=>setSync({...sync,password:e.target.value||null})}/><input type="password" autoComplete="off" aria-label="同步加密口令" placeholder="所有设备共用的加密口令（至少 10 字符）" value={sync.passphrase} onChange={e=>setSync({...sync,passphrase:e.target.value})}/></>}
        {sync.transport==='mqtt'&&<input aria-label="MQTT 主题" value={sync.topic??''} onChange={e=>setSync({...sync,topic:e.target.value})}/>}
        <button disabled={busy||!sync.endpoint} onClick={()=>void run(async()=>{const report=await api.syncNow(sync);setActionResult(`导入 ${report.imported}，删除 ${report.deleted}，跳过 ${report.skipped}，失败设备 ${report.failed??0}`);},'同步已完成',false)}>立即同步</button>
        <button disabled={busy} onClick={()=>void run(async()=>{setOffer((await api.createLanOffer()).address);},'局域网发送已开启，有效期 120 秒',false)}>创建局域网发送</button>
        {offer&&<textarea aria-label="局域网发送地址" readOnly value={offer}/>}<p role="status">{actionResult}</p>
      </div>}
      {tab==='options'&&<>
        <div className="feature-section"><h3>主题与窗口 <Tip text="与亮色、暗色、跟随系统配合使用；两个工作区共享控件布局。窗口位置按当前显示器边界校正。贴边模式隐藏主面板后显示收纳入口。"/></h3>
          <label className="feature-field">视觉主题<select value={options.skin} onChange={e=>setOptions({...options,skin:e.target.value})}><option value="default">默认</option><option value="ocean">海蓝</option><option value="forest">森林</option></select></label>
          <label className="feature-field">文字缩放<input type="number" min={.8} max={1.4} step={.05} value={options.scale} onChange={e=>setOptions({...options,scale:Number(e.target.value)})}/></label>
          <label className="feature-field">唤起位置<select value={options.launch_position} onChange={e=>setOptions({...options,launch_position:e.target.value})}><option value="remember">记住位置</option><option value="mouse">跟随鼠标</option><option value="edge">贴边收纳</option></select></label>
          <label><input type="checkbox" checked={options.compact} onChange={e=>setOptions({...options,compact:e.target.checked})}/>简洁面板</label>
          <label><input type="checkbox" checked={options.mask_previews} onChange={e=>setOptions({...options,mask_previews:e.target.checked})}/>预览脱敏 <Tip text="仅遮蔽可识别的邮箱、长号码和密码字段；不改变存储与搜索，不保证识别所有敏感内容。"/></label>
          <label className="feature-field">自动锁定（分钟）<input type="number" min={1} max={120} value={options.auto_lock_minutes} onChange={e=>setOptions({...options,auto_lock_minutes:Number(e.target.value)})}/></label>
          <label className="feature-field">不记录的应用<Tip text="每行一个进程名（如 KeePass.exe）；配置排除名单后，来源无法识别时也不捕获。策略读取失败时停止捕获，避免隐私排除失效。"/><textarea value={options.excluded_apps.join('\n')} onChange={e=>setOptions({...options,excluded_apps:e.target.value.split('\n').map(v=>v.trim()).filter(Boolean)})}/></label>
          <label className="feature-field">外部编辑器路径<input value={options.external_editor??''} placeholder="留空使用记事本" onChange={e=>setOptions({...options,external_editor:e.target.value||null})}/></label>
          <label className="feature-field">OCR 语言<select value={options.ocr_language??'auto'} onChange={e=>setOptions({...options,ocr_language:e.target.value})}><option value="auto">Windows 用户语言</option><option value="zh-Hans">简体中文</option><option value="en-US">英语</option></select><Tip text="使用已安装的 Windows OCR 语言包，选择不同语言会重新识别并更新缓存。"/></label>
        </div>
        <div className="feature-section"><h3>应用粘贴兼容规则 <Tip text="按进程名精确匹配，不提供未经实机验证的内置应用规则。依次等待修饰键释放、恢复焦点、写入剪贴板，再延迟发送组合键。"/></h3>
          {options.paste_rules.map((rule,index)=><div className="feature-rule" key={index}><input aria-label="应用进程名" value={rule.app} placeholder="应用.exe" onChange={e=>setOptions({...options,paste_rules:options.paste_rules.map((r,i)=>i===index?{...r,app:e.target.value}:r)})}/><select aria-label="粘贴按键" value={rule.chord} onChange={e=>setOptions({...options,paste_rules:options.paste_rules.map((r,i)=>i===index?{...r,chord:e.target.value}:r)})}>{['Ctrl+V','Ctrl+Shift+V','Shift+Insert'].map(v=><option key={v}>{v}</option>)}</select>
          {(['settle_ms','release_ms','read_ms'] as const).map(key=><label key={key}>{({settle_ms:'焦点等待',release_ms:'释放超时',read_ms:'读取等待'})[key]} ms<input aria-label={key} type="number" min={0} max={key==='release_ms'?5000:2000} value={rule[key]} onChange={e=>setOptions({...options,paste_rules:options.paste_rules.map((r,i)=>i===index?{...r,[key]:Number(e.target.value)}:r)})}/></label>)}<button onClick={()=>setOptions({...options,paste_rules:options.paste_rules.filter((_,i)=>i!==index)})}>移除</button></div>)}
          <button onClick={()=>setOptions({...options,paste_rules:[...options.paste_rules,{app:'',chord:'Ctrl+V',settle_ms:40,release_ms:800,read_ms:0}]})}>增加规则</button>
        </div>
        <div className="feature-inline"><button disabled={busy} onClick={()=>void saveOptions()}>保存设置</button><button disabled={busy} onClick={()=>void run(async()=>{setActionResult(await api.exportPortable());},'便携副本已导出',false)}>导出便携目录</button><button disabled={busy} onClick={()=>void run(async()=>{const count=await api.importTextMigration();setActionResult(`导入 ${count} 条文本`);},'只读迁移已完成',false)}>导入文本 JSON / CSV / SQLite</button></div>
        {actionResult&&<p>{actionResult}</p>}
      </>}
      </div><footer role="status" aria-live="polite">{status}</footer>
    </section>
  </div>;
}
