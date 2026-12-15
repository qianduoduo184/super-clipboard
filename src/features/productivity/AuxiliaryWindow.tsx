import {useEffect,useState} from 'react';
import {convertFileSrc} from '@tauri-apps/api/core';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {closeAuxiliaryWindow,getSettings,getSticker,openFromDock,setStickerOptions} from '../history/api';
import {applyThemeMode,getErrorMessage} from '../../lib/settings-model';
import {applyProductivityOptions} from '../../lib/productivity';
export default function AuxiliaryWindow({dock=false}:{dock?:boolean}) {
  const [content,setContent]=useState<{text:string|null;image:string|null}|null>(null);const [opacity,setOpacity]=useState(1);const [scale,setScale]=useState(1);const [pass,setPass]=useState(false);const [error,setError]=useState('');
  useEffect(()=>{if(!dock) void getSticker().then(setContent).catch(e=>setError(getErrorMessage(e,'贴屏内容加载失败')));},[dock]);
  useEffect(()=>{void getSettings().then(settings=>{applyThemeMode(settings.theme_mode);applyProductivityOptions(settings.productivity);}).catch(e=>setError(getErrorMessage(e,'主题加载失败')));},[]);
  useEffect(()=>{function close(e:KeyboardEvent){if(e.key==='Escape') void closeAuxiliaryWindow();}window.addEventListener('keydown',close);return()=>window.removeEventListener('keydown',close);},[]);
  if(dock) return <main className="edge-dock"><button title="打开剪贴板" onClick={()=>void openFromDock()}>剪贴板</button><button title="关闭收纳入口" onClick={()=>void closeAuxiliaryWindow()}>×</button></main>;
  async function options(nextOpacity:number,nextPass:boolean) {try{await setStickerOptions(nextOpacity,nextPass);setOpacity(nextOpacity);setPass(nextPass);}catch(e){setError(getErrorMessage(e,'贴屏设置失败'));}}
  return <main className="sticker-shell"><header onMouseDown={e=>{if(e.target===e.currentTarget) void getCurrentWindow().startDragging();}}><span>已置顶 · {pass?'穿透 10 秒':'可交互'}</span><button onClick={()=>void closeAuxiliaryWindow()} title="关闭贴屏窗口">×</button></header>
    <nav><label>缩放<input type="range" min={.25} max={3} step={.05} value={scale} onChange={e=>setScale(Number(e.target.value))}/></label><label>透明度<input type="range" min={.2} max={1} step={.05} value={opacity} onChange={e=>void options(Number(e.target.value),pass)}/></label><button title="10 秒后自动恢复交互，可通过任务栏关闭窗口" onClick={()=>{void options(opacity,true);window.setTimeout(()=>void options(opacity,false),10000);}}>临时穿透</button></nav>
    {error&&<p role="alert">{error}</p>}<div className="sticker-content">{content?.image?<img style={{width:`${scale*100}%`}} src={convertFileSrc(content.image)} alt="贴屏图片"/>:<pre style={{fontSize:`${scale}em`}}>{content?.text}</pre>}</div></main>;
}
