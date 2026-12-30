import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {mkdir, readFile} from 'node:fs/promises';
import {extname, resolve, sep} from 'node:path';
import {deflateSync} from 'node:zlib';
import {chromium} from 'playwright';
import {createDefaultSettings} from '../src/lib/settings-model.js';
import {verifyPasteRegression} from './paste-regression.mjs';

// Tests the real React pages and CSS using an isolated Tauri command fixture.
// Clipboard writes, file opening and other Windows actions are recorded only.
const port = 1421;
const base = `http://127.0.0.1:${port}`;
const output = resolve('.tmp/ui-checks');
await mkdir(output, {recursive: true});
const manifest = JSON.parse(await readFile('package.json', 'utf8'));
const permissions = JSON.parse(await readFile('src-tauri/capabilities/default.json', 'utf8')).permissions;
const security = JSON.parse(await readFile('src-tauri/tauri.conf.json', 'utf8')).app.security;
const defaults = createDefaultSettings();
defaults.theme_mode = 'system';
defaults.productivity={paste_rules:[],excluded_apps:[],mask_previews:false,auto_lock_minutes:5,skin:'default',scale:1,launch_position:'remember',compact:false,external_editor:null};

function pdfFixture() {
  const objects = ['<< /Type /Catalog /Pages 2 0 R >>', '<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>'];
  for (let page = 1; page <= 2; page++) {
    objects.push(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Resources << /Font << /F1 7 0 R >> >> /Contents ${page === 1 ? 4 : 6} 0 R >>`);
    const stream = `BT /F1 20 Tf 40 720 Td (UI verification page ${page}) Tj ET`;
    objects.push(`<< /Length ${stream.length} >>\nstream\n${stream}\nendstream`);
  }
  objects.push('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>');
  let pdf = '%PDF-1.4\n'; const offsets = [0];
  objects.forEach((object, index) => {offsets.push(pdf.length); pdf += `${index + 1} 0 obj\n${object}\nendobj\n`;});
  const xref = pdf.length;
  pdf += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  pdf += offsets.slice(1).map(offset => `${String(offset).padStart(10, '0')} 00000 n \n`).join('');
  pdf += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF`;
  return Buffer.from(pdf);
}
const pdf = pdfFixture();
function pngFixture() {
  const crc = buffer => {
    let value = 0xffffffff;
    for (const byte of buffer) {
      value ^= byte;
      for (let bit = 0; bit < 8; bit++) value = (value >>> 1) ^ ((value & 1) ? 0xedb88320 : 0);
    }
    return (value ^ 0xffffffff) >>> 0;
  };
  const chunk = (name, data) => {
    const body = Buffer.concat([Buffer.from(name), data]);
    const header = Buffer.alloc(4), checksum = Buffer.alloc(4);
    header.writeUInt32BE(data.length); checksum.writeUInt32BE(crc(body));
    return Buffer.concat([header, body, checksum]);
  };
  const header = Buffer.alloc(13); header.writeUInt32BE(1200); header.writeUInt32BE(200, 4); header[8] = 8; header[9] = 6;
  const pixels = Buffer.alloc((1200 * 4 + 1) * 200);
  for (let y = 0; y < 200; y++) for (let x = 0; x < 1200; x++) {const offset = y * 4801 + 1 + x * 4; pixels[offset] = 47; pixels[offset + 1] = 111; pixels[offset + 2] = 237; pixels[offset + 3] = 255;}
  return Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]), chunk('IHDR', header), chunk('IDAT', deflateSync(pixels)), chunk('IEND', Buffer.alloc(0))]);
}
const image = pngFixture();
const dist = resolve('dist');
const mime = {'.html': 'text/html', '.js': 'application/javascript', '.mjs': 'application/javascript', '.css': 'text/css', '.bcmap': 'application/octet-stream', '.pfb': 'application/octet-stream', '.ttf': 'font/ttf', '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon'};
const server = createServer(async (request, response) => {
  const url = new URL(request.url, base);
  const path = resolve(dist, `.${decodeURIComponent(url.pathname === '/' ? '/index.html' : url.pathname)}`);
  if (!path.startsWith(`${dist}${sep}`)) {response.writeHead(403); response.end(); return;}
  try {const body = await readFile(path); response.writeHead(200, {'Content-Type': mime[extname(path)] || 'application/octet-stream', 'Content-Security-Policy': security.csp}); response.end(body);}
  catch {response.writeHead(404); response.end();}
});
let browser;
try {
  await readFile(resolve(dist, 'index.html'));
  await new Promise((done, reject) => {server.once('error', reject); server.listen(port, '127.0.0.1', done);});
  browser = await chromium.launch({channel: process.env.UI_BROWSER_CHANNEL || 'chrome', headless: true, args: ['--proxy-server=direct://', '--proxy-bypass-list=*']});
  const securityPage = await browser.newPage();
  let remoteRequests = 0;
  await securityPage.route('https://example.com/**', route => {remoteRequests++; return route.abort();});
  await securityPage.goto(base, {waitUntil: 'domcontentloaded'});
  const blocked = await securityPage.evaluate(async () => {
    window.__securityInlineExecuted = false;
    const script = document.createElement('script'); script.textContent = 'window.__securityInlineExecuted = true'; document.body.append(script);
    let networkBlocked = false; try {await fetch('https://example.com/security-probe');} catch {networkBlocked = true;}
    return {inlineBlocked: !window.__securityInlineExecuted, networkBlocked};
  });
  assert.deepEqual(blocked, {inlineBlocked: true, networkBlocked: true});
  assert.equal(remoteRequests, 0, 'CSP must block remote requests before network dispatch');
  await securityPage.close();
  console.log('PASS security: production CSP blocks injected inline scripts and remote connections');
  const profiles = [
    {name: 'default-light', width: 900, height: 680, colorScheme: 'light', deviceScaleFactor: 2},
    {name: 'default-dark', width: 900, height: 680, colorScheme: 'dark', deviceScaleFactor: 2},
    {name: 'minimum-light', width: 760, height: 560, colorScheme: 'light', deviceScaleFactor: 1},
    {name: 'minimum-dark', width: 760, height: 560, colorScheme: 'dark', deviceScaleFactor: 2},
  ];
  for (const profile of profiles) {
    const context = await browser.newContext({viewport: {width: profile.width, height: profile.height}, deviceScaleFactor: profile.deviceScaleFactor, colorScheme: profile.colorScheme});
    const page = await context.newPage();
    page.setDefaultTimeout(7000);
    const errors = []; page.on('pageerror', error => errors.push(error.message));
    await page.route('**/__ui_media/**', route => route.fulfill(route.request().url().endsWith('/pdf') ? {contentType: 'application/pdf', body: pdf} : {contentType: 'image/png', body: image}));
    await page.addInitScript(({defaults, version, permissions, failVersion}) => {
      window.isTauri = true;
      const records = [
        {id: 'text-1', hash: 'text-1', item_type: 'text', preview: '第一条文本记录', content: '第一条文本记录的完整内容', source_app: 'Notepad.exe', size_bytes: 40},
        {id: 'image-1', hash: 'image-1', item_type: 'image', preview: '长条截图', content_path: 'fixture.png', thumbnail_path: 'fixture.png', source_app: 'Paint.exe', size_bytes: 4000},
        {id: 'text-2', hash: 'text-2', item_type: 'text', preview: '第二条文本记录', content: '第二条文本记录的完整内容', source_app: 'Notepad.exe', size_bytes: 40},
      ].map(item => ({favorite: false, pinned: false, created_at: Date.now() * 1000, updated_at: Date.now() * 1000, ...item}));
      const state = window.__uiFixture = {settings: structuredClone(defaults), failSave: false, partialSave: false, delaySave: 0, failFileSettings: false, selectedEverythingPath: 'D:\\Portable Tools\\Everything\\Everything.exe', calls: [], files: new Map(), listeners: {}};
      state.emit = (event, payload = null) => {const listener = state.listeners[event]; if (!listener) throw new Error(`No listener for ${event}`); window[`_${listener.handler}`]({event, id: listener.id, payload});};
      state.visible = true;
      state.tags=[];state.notes={};state.queue={ids:[],completed:0,busy:false,cancelled:false,error:null};state.security={configured:false,unlocked:false};
      state.vault=[{id:'vault-1',title:'保险箱回归记录',content:'vault secret fixture'}];state.vaultCopies=[];state.browserClipboardWrites=[];state.lockVaultOnCopy=false;
      Object.defineProperty(navigator,'clipboard',{value:{writeText:async text=>{state.browserClipboardWrites.push(text);throw new Error('保险箱不得使用浏览器剪贴板写入');}},configurable:true});
      let callbackId = 0;
      window.__TAURI_INTERNALS__ = {
        metadata: {currentWindow: {label: 'main'}, currentWebview: {label: 'main'}},
        transformCallback(callback) {const id = ++callbackId; window[`_${id}`] = callback; return id;},
        convertFileSrc(path, protocol) {return `${location.origin}/__ui_media/${protocol === 'file-preview' && path === 'pdf' ? 'pdf' : 'image'}`;},
        async invoke(command, args = {}) {
          state.calls.push({command, args});
          if (command === 'plugin:window|is_visible') return state.visible;
          if (command === 'hide_main_window' || command === 'show_main_window') {
            if (command === 'show_main_window' && args.expectedRevision != null && args.expectedRevision !== state.visibilityRevision) return;
            state.visibilityRevision = (state.visibilityRevision ?? 0) + 1;
            if (state.deferPaste) {
              state.visible = command === 'show_main_window';
              state.emit('main-window-visibility', state.visible);
            }
            return state.visibilityRevision;
          }
          if (['paste_item', 'batch_paste_items'].includes(command) && state.deferPaste) return new Promise((resolve, reject) => {
            state.pendingPaste.push(failure => failure ? reject(new Error(failure)) : resolve());
          });
          if (command === 'paste_item' && state.failPaste) throw new Error(state.failPaste);
          if (command === 'set_shortcut_capture') { state.captureTarget = args.target; return; }
          if (command === 'get_settings') return structuredClone(state.settings);
          if (command === 'get_feature_dashboard') return {tags:state.tags,metadata:args.id?{item_id:args.id,note:state.notes[args.id]??'',tags:state.tags,ocr:'',encrypted:false,modified_at:0}:null,queue:state.queue,security:state.security,options:state.settings.productivity};
          if (command === 'security_action') {state.security={configured:true,unlocked:args.action!=='lock'};return structuredClone(state.security);}
          if (command === 'vault_action') {
            if (args.action==='copy'&&state.lockVaultOnCopy) state.security.unlocked=false;
            if (!state.security.unlocked) throw new Error('请先解锁加密功能');
            if (args.action==='copy') {if(args.id!=='vault-1'||args.entry!==null) throw new Error('保险箱复制只应提交记录 ID');state.vaultCopies.push(args.id);return [];}
            if (args.action==='list') return structuredClone(state.vault);
            throw new Error(`Unexpected vault action: ${args.action}`);
          }
          if (command === 'save_tag') {state.tags.push(args.tag);return;}
          if (command === 'delete_tag') {state.tags=state.tags.filter(tag=>tag.id!==args.id);return;}
          if (command === 'update_item_metadata') {for(const id of args.ids) state.notes[id]=args.note;return;}
          if (command === 'start_paste_queue') {state.queue={ids:args.ids,completed:0,busy:false,cancelled:false,error:null};return state.queue;}
          if (command === 'cancel_paste_queue') {state.queue.cancelled=true;return;}
          if (command === 'paste_queue_next') {state.queue.completed++;return state.queue;}
          if (command === 'edit_item_text') {const record=records.find(r=>r.id===args.id);record.content=args.text;return;}
          if (command === 'reclaim_resources' || command === 'show_edge_dock') return;
          if (command === 'get_sticker') return {id:'fixture',text:'独立窗口参考文字',image:null};
          if (['set_sticker_options','open_from_dock','close_auxiliary_window'].includes(command)) return;
          if (command === 'update_settings') {
            await new Promise(done => setTimeout(done, state.delaySave));
            if (state.failSave) {if (state.partialSave) state.settings = structuredClone(args.nextSettings); throw new Error('测试保存失败');}
            state.settings = structuredClone(args.nextSettings); return structuredClone(state.settings);
          }
          if (command === 'update_file_search_settings') {
            if (state.failFileSettings) throw new Error('测试路径保存失败');
            if (args.options.everything_path && !/^[A-Za-z]:\\.*\\Everything\.exe$/i.test(args.options.everything_path)) throw new Error('请选择已安装的 Everything.exe');
            state.settings.file_search = structuredClone(args.options); return args.options;
          }
          if (command === 'select_everything_executable') return state.selectedEverythingPath;
          if (command === 'get_diagnostics') return {app_data_dir: 'C:\\UI Test', log_path: 'C:\\UI Test\\app.log', clipboard_shortcut_active: state.clipboardShortcutActive ?? true, file_search_shortcut_active: true};
          if (command === 'check_update') return {available: false};
          if (command === 'set_global_shortcut' || command === 'set_file_search_shortcut') {
            const field = command === 'set_global_shortcut' ? 'global_shortcut' : 'file_search_shortcut';
            const other = field === 'global_shortcut' ? 'file_search_shortcut' : 'global_shortcut';
            if (args.shortcut === state.settings[other]) throw new Error('剪贴板与文件搜索快捷键不能相同');
            state.settings[field] = args.shortcut; if (field === 'global_shortcut') state.clipboardShortcutActive = true; return structuredClone(state.settings);
          }
          if (command === 'plugin:app|version') {
            if (!permissions.includes('core:app:allow-version')) throw new Error('app.version not allowed by capability');
            if (failVersion) throw new Error('simulated native version IPC failure');
            return version;
          }
          if (command === 'get_clipboard_status') return {blocked: false, message: '', required_additional: 0, revision: 0};
          if (command === 'search_items') {
            if (args.query === '缓存回归') {
              const start = args.cursor ? Number(args.cursor.id.slice(6)) + 1 : 0;
              const items = Array.from({length: Math.min(50, 650 - start)}, (_, row) => ({...records[0], id: `cache-${start + row}`, hash: `cache-${start + row}`, item_type: 'text', preview: `缓存回归 ${start + row}`, content: null}));
              const end = start + items.length;
              return {items, next_cursor: end < 650 ? {id: `cache-${end - 1}`, pinned: false, effective_rank: end, updated_at: end} : null};
            }
            if (args.query === '长文回归') return {items: [{...records[0], id: 'long-text', hash: 'long-text', item_type: 'text', preview: '长文回归', content: null}], next_cursor: null};
            return {items: records.filter(item => !args.query || item.preview.includes(args.query)), next_cursor: null};
          }
          if (command === 'get_item_detail') {
            if (args.id === 'long-text') return {...records[0], id: 'long-text', hash: 'long-text', item_type: 'text', preview: '长文回归', content: '长文本内容 😀\n'.repeat(16000)};
            return records.find(item => item.id === args.id) ?? null;
          }
          if (command === 'delete_item') {const index = records.findIndex(item => item.id === args.id); if (index >= 0) records.splice(index, 1); return;}
          if (command === 'select_directory') return 'C:\\UI Test';
          if (command === 'get_file_search_status') return {state: 'ready', exePath: state.settings.file_search.everything_path || 'C:\\Everything.exe', version: '1.4.1', indexReady: true, fastSorts: ['modified_desc', 'modified_asc', 'name_asc', 'name_desc', 'size_desc', 'path_asc'], message: '已连接 Everything'};
          if (command === 'search_files') {
            const request = args.request;
            if (state.deferFileSearch) await new Promise(done => state.pendingFileSearch.push(done));
            if (request.query === '图标回归') {
              const samples = [
                ['MM_WETYPE_20261216.xlog', 'xlog', false], ['settings_diagnostic.log', 'log', false],
                ['scope_v3.json', 'json', false], ['__sentry-breadcrumb2', '', false], ['说明.txt', 'txt', false],
                ['项目说明.docx', 'docx', false], ['预算.xlsx', 'xlsx', false], ['演示.pptx', 'pptx', false],
                ['手册.pdf', 'pdf', false], ['照片.png', 'png', false], ['备份.zip', 'zip', false],
                ['音乐.mp3', 'mp3', false], ['视频.mp4', 'mp4', false], ['index.ts', 'ts', false],
                ['settings.ini', 'ini', false], ['build.ps1', 'ps1', false], ['工具.exe', 'exe', false],
                ['系统.iso', 'iso', false], ['数据.sqlite', 'sqlite', false], ['字体.ttf', 'ttf', false],
                ['快捷方式.lnk', 'lnk', false], ['资料.zip', 'zip', true], ['样本.customextension', 'customextension', false],
              ];
              const items = samples.map(([name, extension, isDirectory], index) => {
                const file = {token: `icons-${index}`, name, extension, isDirectory, fullPath: `C:\\UI Test\\${name}`, size: 1024, modifiedAt: Date.now(), createdAt: Date.now()};
                state.files.set(file.token, file); return file;
              });
              return {requestId: request.requestId, items, total: items.length, nextOffset: null, effectiveSort: request.sort, elapsedMs: 12};
            }
            const extension = request.category === 'images' ? 'svg' : request.category === 'excel' ? 'xlsx' : request.category === 'txt' ? 'txt' : request.category === 'word' ? 'docx' : request.category === 'ppt' ? 'pptx' : request.category === 'archives' ? 'zip' : 'pdf';
            const items = Array.from({length: Math.min(50, 120 - request.offset)}, (_, row) => {
              const index = request.offset + row;
              const item = {token: `file-${extension}-${index}`, name: `${request.rootPath ? '目录文件' : '预览验证'}-${index}.${extension}`, extension, isDirectory: false, fullPath: `C:\\UI Test\\${'很长的文件路径\\'.repeat(8)}预览验证-${index}.${extension}`, size: 1024, modifiedAt: Date.now(), createdAt: Date.now()};
              state.files.set(item.token, item); return item;
            });
            return {requestId: request.requestId, items, total: 120, nextOffset: request.offset + 50 < 120 ? request.offset + 50 : null, effectiveSort: request.sort, elapsedMs: 12};
          }
          if (command === 'get_file_search_detail') return state.files.get(args.token);
          if (command === 'get_file_preview') {
            const file = state.files.get(args.request.token);
            if (file.token.startsWith('icons-')) return {requestId: args.request.requestId, kind: 'unsupported', text: null, sheets: [], rows: [], slide: 0, slideCount: 0, entries: [], mediaToken: null, truncated: false, message: '此格式仅显示文件信息'};
            const kind = file.extension === 'svg' ? 'image' : file.extension === 'xlsx' ? 'table' : ['txt', 'docx'].includes(file.extension) ? 'text' : file.extension === 'pptx' ? 'slides' : file.extension === 'zip' ? 'archive' : 'pdf';
            return {requestId: args.request.requestId, kind, text: '文本预览内容\n'.repeat(300), sheets: kind === 'table' ? ['工作表1', '工作表2'] : [], sheet: args.request.sheet || '工作表1', rows: Array.from({length: 200}, (_, index) => [`第${index + 1}行`, '单元格内容', '100']), slide: args.request.slide || 0, slideCount: 2, entries: [{name: 'archive.txt', isDirectory: false, size: 100}], mediaToken: kind === 'pdf' ? 'pdf' : kind === 'image' ? 'image' : null, truncated: false, message: null};
          }
          if (command === 'toggle_pin' || command === 'toggle_favorite') {const item = records.find(item => item.id === args.id); if (item) item[command === 'toggle_pin' ? 'pinned' : 'favorite'] = !item[command === 'toggle_pin' ? 'pinned' : 'favorite']; return;}
          if (command === 'plugin:event|listen') {const id = ++callbackId; state.listeners[args.event] = {id, handler: args.handler}; return id;}
          if (command === 'plugin:event|unlisten') {if (state.listeners[args.event]?.id === args.eventId) delete state.listeners[args.event]; return;}
          if (command.startsWith('plugin:event|')) return ++callbackId;
          if (['paste_item', 'copy_item', 'cancel_file_search', 'open_file_search_result', 'copy_file_search_path', 'set_recording_enabled'].includes(command) || command.startsWith('plugin:window|')) return;
          throw new Error(`Unexpected test command: ${command}`);
        },
      };
    }, {defaults, version: manifest.version, permissions, failVersion: profile.colorScheme === 'dark'});
    await page.goto(base, {waitUntil: 'domcontentloaded', timeout: 30000});
    await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).waitFor();
    await verifyPasteRegression(page, profile);
    if (process.env.UI_PASTE_ONLY) {await context.close(); continue;}
    const assertStandardTheme = async () => {
      assert.equal(await page.evaluate(() => document.documentElement.dataset.appearance), 'standard');
      assert.equal(await page.locator('.app-shell').evaluate(element => getComputedStyle(element).backdropFilter), 'none');
      assert.equal(await page.locator('.app-shell').evaluate(element => getComputedStyle(element).animationName), 'none');
      assert.ok(!(await page.locator('.app-shell').evaluate(element => getComputedStyle(element).backgroundColor)).startsWith('rgba'), 'standard material must be opaque');
      assert.notEqual(await page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor), 'rgba(0, 0, 0, 0)');
    };
    await assertStandardTheme();
    await page.screenshot({path: resolve(output, `${profile.name}-standard-default.png`)});
    {
      // Windows can advertise reduced transparency even while the user explicitly
      // adjusts this application's material. Their slider must still take effect.
      const cdp = await context.newCDPSession(page);
      await cdp.send('Emulation.setEmulatedMedia', {features: [
        {name: 'prefers-color-scheme', value: profile.colorScheme},
        {name: 'prefers-reduced-transparency', value: 'reduce'},
      ]});
      await page.getByRole('button', {name: '打开设置', exact: true}).click();
      await page.getByRole('button', {name: '诊断与关于', exact: true}).click();
      assert.equal(await page.locator('.setting-row').filter({has: page.getByText('版本', {exact: true})}).locator('small').textContent(), `v${manifest.version} · MIT License`, 'About must display the application version and license even if native IPC fails');
      assert.ok(permissions.includes('core:app:allow-version'), 'the native version command must be authorized');
      const updateDialog = page.waitForEvent('dialog').then(async dialog => {
        assert.equal(dialog.message(), `当前已是最新版本（v${manifest.version}）`);
        await dialog.accept();
      });
      await page.getByRole('button', {name: '检查', exact: true}).click();
      await updateDialog;
      await page.getByRole('button', {name: '外观', exact: true}).click();
      assert.equal(await page.getByRole('slider', {name: '透明度', exact: true}).count(), 0, 'standard theme has no glass controls');
      await page.getByRole('button', {name: '液态玻璃', exact: true}).click();
      await page.locator('.settings-status.success').waitFor();
      assert.equal(await page.evaluate(() => document.documentElement.dataset.appearance), 'glass');
      for (const value of [90, 0, 50]) {
        const slider = page.getByRole('slider', {name: '透明度', exact: true});
        await slider.fill(String(value));
        await slider.dispatchEvent('pointerup');
        await page.locator('.settings-status.success').waitFor();
        const alpha = await page.locator('.app-shell').evaluate(element => {
          const canvas = document.createElement('canvas'); canvas.width = canvas.height = 1;
          const context = canvas.getContext('2d'); context.fillStyle = getComputedStyle(element).backgroundColor;
          context.fillRect(0, 0, 1, 1); return context.getImageData(0, 0, 1, 1).data[3] / 255;
        });
        assert.ok(Math.abs(alpha - (100 - value) / 100) < .005, `material alpha must match transparency ${value}: ${alpha}`);
        assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor), 'rgba(0, 0, 0, 0)');
        assert.equal(await page.evaluate(() => getComputedStyle(document.body).backgroundColor), 'rgba(0, 0, 0, 0)');
      }
      for (const value of [0, 40, 24]) {
        const slider = page.getByRole('slider', {name: '背景模糊', exact: true});
        await slider.fill(String(value)); await slider.dispatchEvent('pointerup');
        await page.locator('.settings-status.success').waitFor();
        assert.ok((await page.locator('.glass-preview-card').evaluate(element => getComputedStyle(element).backdropFilter)).includes(`blur(${value}px)`), 'the effective preview blur must honor manual settings with reduced transparency');
      }
      await page.screenshot({path: resolve(output, `${profile.name}-glass-reduced-transparency.png`)});
      await page.evaluate(() => {window.__uiFixture.failSave = true;});
      await page.getByRole('button', {name: '标准主题', exact: true}).click();
      await page.locator('.settings-status.error').waitFor();
      assert.equal(await page.evaluate(() => document.documentElement.dataset.appearance), 'glass', 'failed theme saves must retain the saved material');
      await page.evaluate(() => {window.__uiFixture.failSave = false;});
      await page.getByRole('button', {name: '重试保存', exact: true}).click();
      await page.locator('.settings-status.success').waitFor();
      await assertStandardTheme();
      assert.equal(await page.getByRole('slider', {name: '透明度', exact: true}).count(), 0);
      await page.getByRole('button', {name: '返回上一页', exact: true}).click();
      await page.getByRole('button', {name: '打开设置', exact: true}).click();
      await page.getByRole('button', {name: '外观', exact: true}).click();
      await assertStandardTheme();
      assert.equal(await page.getByRole('button', {name: '标准主题', exact: true}).getAttribute('aria-pressed'), 'true', 'theme selection must survive reopening settings');
      await page.getByRole('button', {name: '液态玻璃', exact: true}).click();
      await page.locator('.settings-status.success').waitFor();
      assert.equal(await page.getByRole('slider', {name: '透明度', exact: true}).inputValue(), '50');
      assert.equal(await page.getByRole('slider', {name: '背景模糊', exact: true}).inputValue(), '24');
      await cdp.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: profile.colorScheme}]});
      await page.getByRole('button', {name: '返回上一页', exact: true}).click();
      console.log(`PASS ${profile.name}: version capability and effective material transparency`);
      if (process.env.UI_APPEARANCE_ONLY) {await context.close(); continue;}
    }
    {
      await page.evaluate(() => {
        window.__uiFixture.deferFileSearch = true;
        window.__uiFixture.pendingFileSearch = [];
        window.__uiFixture.emit('open-clipboard');
        window.__uiFixture.emit('open-file-search');
      });
      await page.getByRole('textbox', {name: '搜索本机文件'}).waitFor();
      await page.waitForFunction(() => window.__uiFixture.pendingFileSearch.length > 0);
      await page.waitForTimeout(250);
      await page.evaluate(() => window.__uiFixture.pendingFileSearch.shift()());
      await page.locator('[aria-label="文件搜索结果"][aria-busy="false"]').waitFor({timeout: 1000});
      assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'search_files').length), 1, 'opening files must not supersede an identical initial query');
      await page.evaluate(() => {window.__uiFixture.deferFileSearch = false;});
      await page.getByRole('textbox', {name: '搜索本机文件'}).fill('切换保持');
      await page.waitForFunction(() => window.__uiFixture.calls.some(call => call.command === 'search_files' && call.args.request.query === '切换保持'));
      await page.locator('[aria-label="文件搜索结果"][aria-busy="false"]').waitFor();
      const beforeSwitch = await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'search_files').length);
      await page.evaluate(() => window.__uiFixture.emit('open-clipboard'));
      await page.getByRole('textbox', {name: '搜索剪贴板记录'}).waitFor();
      await page.evaluate(() => window.__uiFixture.emit('open-file-search'));
      await page.waitForFunction(() => document.querySelector('[aria-label="搜索本机文件"]')?.value === '切换保持', null, {timeout: 1000});
      await page.locator('[aria-label="文件搜索结果"][aria-busy="false"]').waitFor();
      assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'search_files').length), beforeSwitch, 'reopening a fresh file page must reuse its results');
      await page.evaluate(() => {window.__uiFixture.deferFileSearch = true;});
      await page.getByRole('textbox', {name: '搜索本机文件'}).fill('切换进行中');
      await page.waitForFunction(() => window.__uiFixture.pendingFileSearch.length === 1);
      const pendingId = await page.evaluate(() => window.__uiFixture.calls.findLast(call => call.command === 'search_files').args.request.requestId);
      await page.evaluate(() => window.__uiFixture.emit('open-clipboard'));
      await page.getByRole('textbox', {name: '搜索剪贴板记录'}).waitFor();
      await page.evaluate(() => window.__uiFixture.emit('open-file-search'));
      await page.waitForFunction(() => window.__uiFixture.pendingFileSearch.length === 2);
      assert.ok(await page.evaluate(id => window.__uiFixture.calls.some(call => call.command === 'cancel_file_search' && call.args.requestId === id), pendingId), 'leaving an in-flight file page must cancel its own request');
      assert.ok(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'cancel_file_search').every(call => Number.isInteger(call.args.requestId))), 'page cancellation must always be scoped');
      await page.evaluate(() => {window.__uiFixture.deferFileSearch = false; while (window.__uiFixture.pendingFileSearch.length) window.__uiFixture.pendingFileSearch.shift()();});
      await page.locator('[aria-label="文件搜索结果"][aria-busy="false"]').waitFor({timeout: 1000});
      await page.getByRole('button', {name: '清空文件搜索', exact: true}).click();
      await page.waitForFunction(() => document.querySelector('[aria-label="搜索本机文件"]')?.value === '');
      await page.locator('[aria-label="文件搜索结果"][aria-busy="false"]').waitFor();
      await page.evaluate(() => window.__uiFixture.emit('open-clipboard'));
      await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).waitFor();
      console.log(`PASS ${profile.name}: delayed first file response and cached workspace switching`);
      if (process.env.UI_REGRESSION_ONLY === 'workspace-switch') {await context.close(); continue;}
    }
    await page.evaluate(() => {window.__uiFixture.clipboardShortcutActive = false;});
    await page.getByRole('button', {name: '打开设置', exact: true}).click();
    await page.getByRole('button', {name: '快捷键', exact: true}).click();
    await page.getByRole('alert').filter({hasText: '剪贴板快捷键未启用'}).waitFor();
    await page.evaluate(() => {window.__uiFixture.clipboardShortcutActive = true;});
    await page.keyboard.press('Escape');
    await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).waitFor();
    assert.ok((await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).innerText()).includes('1 分钟前'));
    const assertHistoryTextAlignment = async () => {
      const layout = await page.locator('.history-item').evaluateAll(rows => rows.map(row => {
        const rect = selector => {const r = (selector ? row.querySelector(selector) : row).getBoundingClientRect(); return {x:r.x,y:r.y,width:r.width,height:r.height};};
        return {image:row.classList.contains('image-row'),row:rect(),main:rect('.workspace-row-description'),title:rect('.item-preview-line'),meta:rect('.item-meta')};
      }));
      const image = layout.find(row => row.image);
      const text = layout.find(row => !row.image);
      assert.ok(image && text, 'mixed image and text rows must be visible');
      assert.ok(Math.abs(image.main.x - text.main.x) <= .5, `image and text columns must align: ${JSON.stringify(layout)}`);
      for (const row of [image,text]) {
        const gap = row.meta.y - row.title.y - row.title.height;
        assert.ok(gap >= 4 && gap <= 8, `title and source must stay together: ${JSON.stringify(row)}`);
        assert.ok(Math.abs(row.main.y + row.main.height/2 - row.row.y - row.row.height/2) <= 1, `text block must be centered: ${JSON.stringify(row)}`);
      }
    };
    await assertHistoryTextAlignment();
    const search = page.getByRole('textbox', {name: '搜索剪贴板记录'});
    const sourceFilter = page.getByRole('textbox', {name: '剪贴板来源应用'});
    await sourceFilter.fill('Office WPS'); await sourceFilter.press('Enter');
    await page.waitForFunction(() => window.__uiFixture.calls.findLast(call => call.command === 'search_items')?.args.query === 'app:"Office WPS"');
    await sourceFilter.fill(''); await sourceFilter.press('Enter');
    await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).waitFor();
    await page.getByRole('button', {name: '文本', exact: true}).click();
    await page.getByRole('button', {name: '仅收藏', exact: true}).click();
    await page.waitForFunction(() => {const filters = window.__uiFixture.calls.findLast(call => call.command === 'search_items')?.args.filters; return filters?.favorites_only && filters?.item_type === 'text';});
    await page.getByRole('button', {name: '仅收藏', exact: true}).click();
    await page.getByRole('button', {name: '全部', exact: true}).click();
    await page.locator('.workspace-filter-menu summary').click();
    await sourceFilter.focus(); await page.keyboard.press('Escape');
    assert.equal(await page.locator('.workspace-filter-menu').getAttribute('open'), null);
    await page.getByRole('combobox', {name: '列表密度'}).selectOption('comfortable');
    assert.equal((await page.locator('.history-item').first().boundingBox()).height, 80);
    await page.getByRole('combobox', {name: '列表密度'}).selectOption('compact');
    assert.equal((await page.locator('.history-item').first().boundingBox()).height, 64);
    const workspaceBounds = () => page.evaluate(() => Object.fromEntries(['.workspace-header', '.app-mark', '.workspace-header h1', '.toolbar-actions', '.workspace-tabs', '.workspace-header [aria-label="打开设置"]', '.search-row', '.search-row > svg', '.search-row input', '.workspace-types', '.workspace-scope', '.workspace-results-toolbar', '.workspace-split', '.workspace-details', '.workspace-action-bar', '.workspace-status-bar'].map(selector => {const box = document.querySelector(selector).getBoundingClientRect(); return [selector, {x: box.x, y: box.y, width: box.width, height: box.height}];})));
    const clipboardBounds = await workspaceBounds();
    const clipboardPanelTop = (await page.locator('.content-grid').boundingBox()).y;
    await search.fill('7');assert.equal(await search.inputValue(),'7');
    await page.waitForFunction(()=>window.__uiFixture.calls.some(c=>c.command==='search_items'&&c.args.query==='7'));
    await page.getByRole('button',{name:'粘贴记录：第一条文本记录',exact:true}).waitFor({state:'detached'});
    await search.fill('');await page.getByRole('button',{name:'粘贴记录：第一条文本记录',exact:true}).waitFor();
    await search.press('Control+2');
    assert.equal(await page.evaluate(()=>window.__uiFixture.calls.findLast(c=>c.command==='paste_item').args.id),'image-1');
    await page.getByRole('button',{name:'预览记录：第一条文本记录',exact:true}).click();
    await search.press('Shift+Enter');
    assert.equal(await page.evaluate(()=>window.__uiFixture.calls.findLast(c=>c.command==='paste_item').args.plainText),true);
    await page.evaluate(()=>{window.__uiFixture.calls=window.__uiFixture.calls.filter(c=>!['paste_item','hide_main_window'].includes(c.command));});
    await page.getByRole('button',{name:'打开效率与隐私',exact:true}).click();
    const features=page.getByRole('dialog',{name:'效率与隐私'});await features.waitFor();
    await features.getByRole('textbox',{name:'标签名称',exact:true}).fill('工作');
    await features.getByRole('button',{name:'添加',exact:true}).click();
    await features.getByText('工作',{exact:true}).waitFor();
    await features.getByRole('textbox',{name:'条目备注',exact:true}).fill('UI 回归备注');
    await features.getByRole('button',{name:'应用到所选条目',exact:true}).click();
    await features.getByRole('status').filter({hasText:'标签与备注已应用'}).waitFor();
    assert.equal(await page.evaluate(()=>window.__uiFixture.notes['text-1']),'UI 回归备注');
    await features.getByRole('button',{name:'建立队列',exact:true}).click();
    await features.getByRole('status').filter({hasText:'队列已建立'}).waitFor();
    await features.getByRole('button',{name:'体验',exact:true}).click();
    await features.getByRole('combobox',{name:'视觉主题',exact:true}).selectOption('forest');
    await features.getByRole('button',{name:'保存设置',exact:true}).click();
    await features.getByRole('status').filter({hasText:'设置已保存'}).waitFor();
    assert.equal(await page.evaluate(()=>document.documentElement.dataset.skin),'forest');
    assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--primary').trim()), '#32825c', 'glass must preserve custom accents in light and dark modes');
    await features.getByRole('spinbutton',{name:'文字缩放',exact:true}).fill('1.2');
    await features.getByRole('button',{name:'保存设置',exact:true}).click();
    await page.waitForFunction(()=>Math.abs(parseFloat(getComputedStyle(document.querySelector('.feature-panel')).fontSize)-16.8)<.1);
    await features.getByRole('spinbutton',{name:'文字缩放',exact:true}).fill('1');
    await features.getByRole('button',{name:'保存设置',exact:true}).click();
    await page.waitForFunction(()=>document.documentElement.style.getPropertyValue('--ui-scale')==='1');
    const featureBox=await features.boundingBox();assert.ok(featureBox.x>=0&&featureBox.y>=0&&featureBox.x+featureBox.width<=profile.width+.5&&featureBox.y+featureBox.height<=profile.height+.5);
    await page.screenshot({path:resolve(output,`${profile.name}-productivity.png`)});
    await features.getByRole('button',{name:'安全',exact:true}).click();
    await features.getByLabel('加密口令',{exact:true}).fill('vault test password');
    await features.getByRole('button',{name:'设置口令',exact:true}).click();
    await features.getByRole('status').filter({hasText:'已解锁'}).waitFor();
    await features.getByRole('button',{name:'加载保险箱',exact:true}).click();
    const vaultEntry=features.locator('details').filter({hasText:'保险箱回归记录'});
    await vaultEntry.locator('summary').click();
    await vaultEntry.getByRole('button',{name:'复制',exact:true}).click();
    await features.getByRole('status').filter({hasText:'保险箱内容已复制到系统剪贴板'}).waitFor();
    assert.deepEqual(await page.evaluate(()=>window.__uiFixture.vaultCopies),['vault-1']);
    assert.deepEqual(await page.evaluate(()=>window.__uiFixture.browserClipboardWrites),[]);
    await page.evaluate(()=>{window.__uiFixture.lockVaultOnCopy=true;});
    await vaultEntry.getByRole('button',{name:'复制',exact:true}).click();
    await features.getByRole('status').filter({hasText:'请先解锁加密功能'}).waitFor();
    assert.deepEqual(await page.evaluate(()=>window.__uiFixture.vaultCopies),['vault-1']);
    assert.deepEqual(await page.evaluate(()=>window.__uiFixture.browserClipboardWrites),[]);
    await features.getByRole('button',{name:'立即锁定',exact:true}).click();
    await features.getByRole('status').filter({hasText:'已锁定'}).waitFor();
    await features.getByRole('button',{name:'关闭效率面板',exact:true}).click();
    console.log(`PASS ${profile.name}: Ctrl digits, Shift+Enter, tags, notes, queue, themes and feature panel bounds`);
    await search.focus();
    assert.equal(await search.evaluate(element => getComputedStyle(element).outlineStyle), 'none');
    assert.notEqual(await page.locator('.search-row').evaluate(element => getComputedStyle(element).boxShadow), 'none');
    assert.ok(!(await search.getAttribute('placeholder')).includes('来源'));
    await page.getByRole('button', {name: '粘贴记录：长条截图', exact: true}).hover();
    assert.notEqual(await page.locator('.history-item.selected').evaluate(element => getComputedStyle(element).backgroundColor), await page.getByRole('button', {name: '粘贴记录：长条截图', exact: true}).evaluate(element => getComputedStyle(element).backgroundColor));
    await assertHistoryTextAlignment();
    assert.ok((await page.locator('.detail-record-name').textContent()).includes('第一条文本记录'));
    await page.getByRole('button', {name: '预览记录：长条截图', exact: true}).click();
    await page.getByRole('img', {name: '长条截图', exact: true}).waitFor();
    await assertHistoryTextAlignment();
    await page.waitForFunction(() => {const image = document.querySelector('.image-media-scroll canvas'); const scroll = document.querySelector('.image-media-scroll'); return image?.dataset.ready === 'true' && image.clientWidth === scroll.clientWidth;});
    assert.ok(await page.locator('.image-media-scroll canvas').evaluate(canvas => canvas.width * canvas.height <= 4_000_000));
    assert.equal(await page.locator('.image-media-scroll img').count(), 0);
    await page.getByRole('combobox', {name: '图片缩放'}).selectOption('actual');
    await page.waitForFunction(() => document.querySelector('.image-media-scroll img')?.clientWidth === 1200);
    await page.locator('.image-media-scroll').evaluate(element => {element.scrollLeft = 100;});
    assert.ok(await page.locator('.image-media-scroll').evaluate(element => element.scrollLeft > 0));
    await page.getByRole('button', {name: '放大查看', exact: true}).click();
    const dialog = page.getByRole('dialog'); await dialog.waitFor();
    await page.keyboard.press('Shift+Tab'); await page.keyboard.press('Tab');
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), '关闭放大预览');
    await page.keyboard.press('Escape'); await dialog.waitFor({state: 'detached'});
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), '放大查看');
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'hide_main_window').length), 0);
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'paste_item').length), 0);
    await page.evaluate(() => { window.__uiFixture.failPaste = '未记录粘贴目标，请从目标应用重新唤起面板'; });
    await page.getByRole('button', {name: '粘贴记录：长条截图', exact: true}).click();
    await page.getByText('未记录粘贴目标，请从目标应用重新唤起面板', {exact: true}).waitFor();
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.findLast(call => call.command === 'paste_item').args.id), 'image-1');
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'show_main_window').length), 1);
    await search.fill('长条');
    await page.waitForFunction(() => window.__uiFixture.calls.findLast(call => call.command === 'search_items')?.args.query === '长条');
    await page.getByRole('button', {name: '粘贴记录：长条截图', exact: true}).waitFor();
    await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).waitFor({state: 'detached'});
    await page.getByRole('button', {name: '清空剪贴板搜索', exact: true}).click();
    await page.waitForFunction(() => window.__uiFixture.calls.findLast(call => call.command === 'search_items')?.args.query === '');
    await page.getByRole('button', {name: '预览记录：第一条文本记录', exact: true}).click();
    await page.evaluate(() => {
      window.__uiFixture.failPaste = null;
      window.__uiFixture.calls = window.__uiFixture.calls.filter(call => !['paste_item', 'hide_main_window', 'show_main_window'].includes(call.command));
    });
    console.log(`PASS ${profile.name}: failed image paste restores the window, reports the target error and keeps search responsive`);
    await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).click();
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'paste_item').length), 1);
    await page.screenshot({path: resolve(output, `${profile.name}-clipboard.png`)});
    const clipboardGrid = await page.locator('.content-grid').boundingBox();
    const clipboardPane = await page.locator('.detail-pane').boundingBox();
    assert.ok(clipboardPane.x + clipboardPane.width <= clipboardGrid.x + clipboardGrid.width + 0.5);
    const clipboardHandle = await page.getByRole('separator').boundingBox();
    await page.mouse.move(clipboardHandle.x + clipboardHandle.width / 2, clipboardHandle.y + clipboardHandle.height / 2);
    await page.mouse.down(); await page.mouse.move(clipboardHandle.x - 20, clipboardHandle.y + clipboardHandle.height / 2); await page.mouse.up();
    assert.ok((await page.locator('.detail-pane').boundingBox()).width > clipboardPane.width);
    await page.getByRole('separator').focus(); await page.keyboard.press('End');
    assert.ok(await page.locator('.history-item').evaluateAll(rows => rows.every(row => Math.abs(row.getBoundingClientRect().height - Number.parseFloat(row.style.minHeight)) < 0.5)));
    await assertHistoryTextAlignment();
    await page.keyboard.press('ArrowRight');
    await page.getByRole('button', {name: '粘贴记录：第二条文本记录', exact: true}).click({modifiers: ['Control']});
    await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).click({modifiers: ['Control']});
    assert.equal(await page.locator('.history-item[aria-current="true"]').count(), 1);
    assert.equal(await page.locator('.history-item input:checked').count(), 2);
    assert.ok((await page.locator('.detail-record-name').innerText()).includes('第一条文本记录'));
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'paste_item').length), 1);
    await page.getByRole('button', {name: '取消选择', exact: true}).click();
    const actions = page.locator('.detail-actions');
    await actions.getByRole('button', {name: '仅复制', exact: true}).click();
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'copy_item').length), 1);
    await actions.getByLabel('更多操作', {exact: true}).click(); await actions.getByRole('button', {name: '置顶', exact: true}).click(); await actions.getByLabel('更多操作', {exact: true}).click();
    await actions.getByRole('button', {name: '取消置顶', exact: true}).waitFor();
    await actions.getByRole('button', {name: '收藏', exact: true}).click(); await actions.getByLabel('更多操作', {exact: true}).click();
    await actions.getByRole('button', {name: '取消收藏', exact: true}).waitFor();
    await actions.getByRole('button', {name: '删除当前记录', exact: true}).click();
    await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).waitFor({state: 'detached'});
    console.log(`PASS ${profile.name}: clipboard selection, focus, image preview and one-click paste`);

    await search.fill('长文回归');
    await page.getByRole('button', {name: '下一段', exact: true}).waitFor();
    assert.ok((await page.locator('.detail-content').textContent()).length <= 16385);
    await page.getByRole('button', {name: '下一段', exact: true}).click();
    assert.ok((await page.locator('.detail-content').textContent()).length <= 16385);
    await page.getByRole('button', {name: '仅复制', exact: true}).click();
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.findLast(call => call.command === 'copy_item').args.id), 'long-text');
    await page.evaluate(() => {window.__uiFixture.visible = false; window.__uiFixture.emit('main-window-visibility', false);});
    await page.locator('.detail-content').waitFor({state: 'detached'});
    assert.equal(await search.inputValue(), '长文回归');
    await page.evaluate(() => {window.__uiFixture.visible = true; window.__uiFixture.emit('main-window-visibility', true);});
    await page.getByRole('button', {name: '下一段', exact: true}).waitFor();
    if (profile.name === 'default-light') {
      await search.fill('缓存回归');
      await page.getByRole('button', {name: '粘贴记录：缓存回归 0', exact: true}).waitFor();
      for (let index = 0; index < 12; index++) {
        const before = await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'search_items' && call.args.query === '缓存回归').length);
        await page.locator('.history-list').evaluate(element => {element.scrollTop = element.scrollHeight;});
        await page.waitForFunction(before => window.__uiFixture.calls.filter(call => call.command === 'search_items' && call.args.query === '缓存回归').length > before, before);
        await page.waitForTimeout(60);
      }
      assert.ok(await page.locator('.history-spacer').evaluate(element => Number.parseFloat(element.style.height) <= 500 * 66));
      for (let index = 0; index < 4; index++) {
        await page.locator('.history-list').evaluate(element => {element.scrollTop = 0;});
        await page.waitForTimeout(120);
      }
      await page.locator('.history-list').evaluate(element => {element.scrollTop = 0;});
      await page.getByRole('button', {name: '粘贴记录：缓存回归 0', exact: true}).waitFor();
    }
    await search.fill('');
    console.log(`PASS ${profile.name}: bounded long text, full-copy command and history cache reload`);

    await page.getByRole('button', {name: '文件搜索', exact: true}).click();
    const results = page.locator('.file-results'); await results.getByRole('option').first().waitFor();
    const assertFileIcon = async (kind, badge) => {
      await page.waitForFunction(kind => document.querySelector('.file-result.selected [data-file-icon]')?.dataset.fileIcon === kind
        && document.querySelector('.file-detail-header [data-file-icon]')?.dataset.fileIcon === kind, kind);
      const appearance = await page.evaluate(() => {
        const row = document.querySelector('.file-result.selected');
        const listIcon = row.querySelector('[data-file-icon]');
        const detailIcon = document.querySelector('.file-detail-header [data-file-icon]');
        const rect = element => {const box = element.getBoundingClientRect(); return {x: box.x, y: box.y, right: box.right, bottom: box.bottom};};
        return {list: listIcon.outerHTML, detail: detailIcon.outerHTML, badge: listIcon.querySelector('.file-type-badge')?.textContent ?? '',
          color: getComputedStyle(listIcon).color, shape: listIcon.querySelector('svg').innerHTML, iconBox: rect(listIcon), rowBox: rect(row)};
      });
      assert.equal(appearance.list, appearance.detail, 'result and detail must show the same file icon');
      assert.equal(appearance.badge, badge);
      assert.ok(appearance.iconBox.x >= appearance.rowBox.x && appearance.iconBox.right <= appearance.rowBox.right
        && appearance.iconBox.y >= appearance.rowBox.y && appearance.iconBox.bottom <= appearance.rowBox.bottom, 'file icon must fit inside the result row');
      return appearance;
    };
    await assertFileIcon('pdf', 'PDF');
    await page.waitForTimeout(150);
    const beforeBackgroundEvents = await page.evaluate(() => window.__uiFixture.calls.filter(call => ['search_items', 'get_item_detail'].includes(call.command)).length);
    await page.evaluate(() => {for (let i = 0; i < 5; i++) window.__uiFixture.emit('clipboard-changed');});
    await page.waitForTimeout(250);
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => ['search_items', 'get_item_detail'].includes(call.command)).length), beforeBackgroundEvents, 'file workspace must not refresh clipboard history');
    const filesBounds = await workspaceBounds();
    assert.ok(Math.abs(clipboardPanelTop - (await page.locator('.file-search-grid').boundingBox()).y) < 0.5, 'result panels differ between workspaces');
    for (const [selector, box] of Object.entries(clipboardBounds)) {
      for (const key of selector.endsWith('h1') ? ['x', 'y', 'height'] : ['x', 'y', 'width', 'height']) assert.ok(Math.abs(box[key] - filesBounds[selector][key]) < 0.5, `${selector} ${key} differs between workspaces`);
    }
    assert.equal(await page.getByRole('button', {name: '文件搜索', exact: true}).getAttribute('aria-pressed'), 'true');
    assert.equal(await page.getByRole('button', {name: '剪贴板', exact: true}).getAttribute('aria-pressed'), 'false');
    await page.waitForFunction(() => document.querySelector('.file-pdf canvas')?.dataset.renderedPage === '1');
    const fileSnapshot = await page.evaluate(() => ({selected: document.querySelector('.file-result.selected strong').textContent, scroll: document.querySelector('.file-results').scrollTop, calls: window.__uiFixture.calls.filter(call => ['get_file_preview', 'search_files'].includes(call.command)).length}));
    await page.evaluate(() => {window.__uiFixture.visible = false; window.__uiFixture.emit('main-window-visibility', false);});
    await page.locator('.file-pdf canvas').waitFor({state: 'detached'});
    await page.waitForTimeout(200);
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => ['get_file_preview', 'search_files'].includes(call.command)).length), fileSnapshot.calls);
    await page.evaluate(() => {window.__uiFixture.visible = true; window.__uiFixture.emit('main-window-visibility', true);});
    await page.waitForFunction(() => document.querySelector('.file-pdf canvas')?.dataset.renderedPage === '1');
    assert.equal(await page.locator('.file-result.selected strong').textContent(), fileSnapshot.selected);
    assert.equal(await results.evaluate(element => element.scrollTop), fileSnapshot.scroll);
    assert.equal(await page.locator('.file-information').getAttribute('open'), null);
    await page.locator('.file-information summary').click();
    assert.ok((await page.locator('.file-preview-body').boundingBox()).height > (await page.locator('.file-detail').boundingBox()).height * 0.35);
    await page.locator('.file-information summary').click();
    await page.locator('.file-information summary').focus(); await page.keyboard.press('Enter');
    assert.equal(await page.locator('.file-information').getAttribute('open'), '');
    await page.keyboard.press('Enter');
    assert.equal(await page.locator('.file-information').getAttribute('open'), null);
    assert.ok(await page.getByRole('combobox', {name: '文件排序'}).evaluate(element => !!element.closest('.file-results-toolbar')));
    assert.ok(await results.getByRole('option').first().evaluate(element => element.clientHeight <= 64));
    const canvas = await page.locator('.file-pdf canvas').evaluate(element => ({pixels: element.width, width: element.getBoundingClientRect().width}));
    assert.ok(Math.abs(canvas.pixels / canvas.width - profile.deviceScaleFactor) < 0.02);
    await page.getByRole('combobox', {name: 'PDF 缩放'}).selectOption('actual');
    await page.waitForFunction(() => Math.abs(document.querySelector('.file-pdf canvas')?.getBoundingClientRect().width - 600) < 1);
    const controls = page.locator('.file-pdf .file-preview-controls'); const controlBefore = await controls.boundingBox();
    await page.locator('.file-pdf .file-media-scroll').evaluate(element => {element.scrollTop = 200;});
    assert.equal(Math.round((await controls.boundingBox()).y), Math.round(controlBefore.y));
    await controls.getByRole('button', {name: '下一页', exact: true}).click();
    await page.waitForFunction(() => document.querySelector('.file-pdf .file-preview-controls')?.textContent.includes('2 / 2'));
    await controls.getByRole('button', {name: '放大查看', exact: true}).click(); await page.getByRole('dialog').waitFor();
    await page.getByRole('button', {name: '关闭放大预览', exact: true}).click(); await page.getByRole('dialog').waitFor({state: 'detached'});
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), '放大查看');
    await page.getByRole('combobox', {name: 'PDF 缩放'}).selectOption('fit');
    await page.getByRole('combobox', {name: '列表密度'}).selectOption('comfortable');
    assert.equal((await results.getByRole('option').first().boundingBox()).height, 80);
    await assertFileIcon('pdf', 'PDF');
    await page.getByRole('combobox', {name: '列表密度'}).selectOption('compact');
    const separator = page.getByRole('separator'); const panelBefore = await page.locator('.file-detail').boundingBox();
    const handle = await separator.boundingBox();
    await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
    await page.mouse.down(); await page.mouse.move(handle.x - 18, handle.y + handle.height / 2); await page.mouse.up();
    assert.ok((await page.locator('.file-detail').boundingBox()).width > panelBefore.width);
    await separator.focus(); await page.keyboard.press('ArrowLeft');
    assert.ok((await page.locator('.file-detail').boundingBox()).width > panelBefore.width);
    await separator.press('Home');
    assert.equal(await separator.getAttribute('aria-valuenow'), '25');
    const narrowDetail = await page.locator('.file-detail').boundingBox();
    for (const action of await page.locator('.file-detail-actions > button, .file-detail-actions > details').all()) {
      const box = await action.boundingBox(); assert.ok(box.x >= narrowDetail.x && box.x + box.width <= narrowDetail.x + narrowDetail.width + .5, 'narrow detail actions must fit');
    }
    await separator.press('End'); assert.equal(await separator.getAttribute('aria-valuenow'), '75');
    await separator.press('Home'); await separator.press('ArrowLeft');
    await page.getByRole('button', {name: '显示详情预览', exact: true}).click();
    assert.equal(await page.locator('.file-detail').count(), 0); assert.equal(await separator.count(), 0);
    assert.ok((await results.boundingBox()).width > profile.width * 0.7);
    await page.getByRole('button', {name: '显示详情预览', exact: true}).click();
    await page.locator('.file-pagination').getByRole('button', {name: '下一页', exact: true}).click();
    await results.getByRole('option', {name: /预览验证-50/}).waitFor();
    await page.getByRole('combobox', {name: '文件排序'}).selectOption('name_asc');
    await results.getByRole('option', {name: /预览验证-0\.pdf/}).waitFor();
    const searchFiles = page.getByRole('textbox', {name: '搜索本机文件'}); await searchFiles.focus(); await page.keyboard.press('ArrowDown');
    await page.waitForFunction(() => document.querySelector('.file-result.selected strong')?.textContent.includes('-1.pdf'));
    await page.waitForFunction(() => document.querySelector('.file-pdf canvas')?.dataset.renderedPage === '1');
    await page.screenshot({path: resolve(output, `${profile.name}-files.png`)});
    await page.getByRole('combobox', {name: '搜索目录', exact: true}).selectOption('__choose__');
    await page.waitForFunction(() => window.__uiFixture.calls.filter(call => call.command === 'search_files').slice(-1)[0]?.args.request.rootPath === 'C:\\UI Test');
    await results.getByRole('option', {name: /目录文件-0/}).waitFor();
    await page.getByRole('combobox', {name: '搜索目录', exact: true}).selectOption('');
    await results.getByRole('option', {name: /预览验证-0\.pdf/}).waitFor();
    await page.locator('.file-detail-actions').getByRole('button', {name: '打开', exact: true}).click();
    await page.locator('.file-detail-actions').getByLabel('更多操作', {exact: true}).click(); await page.locator('.file-detail-actions').getByRole('button', {name: '定位所在目录', exact: true}).click();
    await page.locator('.file-detail-actions').getByRole('button', {name: '复制路径', exact: true}).click();
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'open_file_search_result').length), 2);
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'copy_file_search_path').length), 1);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth));
    console.log(`PASS ${profile.name}: compact rows, split pane, PDF DPI/scroll/zoom, paging, sorting and keyboard`);

    await page.getByRole('combobox', {name: '更多类型', exact: true}).selectOption('excel'); await page.locator('.file-table tbody tr').first().waitFor(); await assertFileIcon('spreadsheet', 'XLSX');
    await page.getByRole('combobox', {name: '工作表', exact: true}).selectOption('工作表2');
    await page.getByRole('combobox', {name: '更多类型', exact: true}).selectOption('txt'); await page.locator('.file-text').waitFor(); await assertFileIcon('text', 'TXT');
    await page.getByRole('combobox', {name: '更多类型', exact: true}).selectOption('word'); await page.locator('.file-text').waitFor(); await assertFileIcon('word', 'DOCX');
    await page.getByRole('combobox', {name: '更多类型', exact: true}).selectOption('ppt'); await page.getByRole('button', {name: '下一张', exact: true}).waitFor(); await assertFileIcon('presentation', 'PPTX');
    await page.getByRole('button', {name: '下一张', exact: true}).click(); await page.waitForFunction(() => document.querySelector('.file-preview-body .file-preview-controls')?.textContent.includes('2 / 2'));
    await page.getByRole('combobox', {name: '更多类型', exact: true}).selectOption('archives'); await page.locator('.file-archive-list').getByText('archive.txt', {exact: true}).waitFor(); await assertFileIcon('archive', 'ZIP');
    await page.getByRole('button', {name: '图片', exact: true}).click(); await page.getByRole('combobox', {name: '图片缩放'}).waitFor(); await assertFileIcon('image', 'SVG');
    await page.getByRole('button', {name: '全部', exact: true}).click();
    await searchFiles.fill('图标回归');
    await results.getByRole('option', {name: /MM_WETYPE_20261216/}).waitFor();
    await assertFileIcon('log', 'XLOG');
    await page.screenshot({path: resolve(output, `${profile.name}-file-icons.png`)});
    const iconCases = [
      ['MM_WETYPE_20261216.xlog', 'log', 'XLOG'], ['settings_diagnostic.log', 'log', 'LOG'],
      ['scope_v3.json', 'data', 'JSON'], ['__sentry-breadcrumb2', 'file', ''], ['说明.txt', 'text', 'TXT'],
      ['项目说明.docx', 'word', 'DOCX'], ['预算.xlsx', 'spreadsheet', 'XLSX'], ['演示.pptx', 'presentation', 'PPTX'],
      ['手册.pdf', 'pdf', 'PDF'], ['照片.png', 'image', 'PNG'], ['备份.zip', 'archive', 'ZIP'],
      ['音乐.mp3', 'audio', 'MP3'], ['视频.mp4', 'video', 'MP4'], ['index.ts', 'code', 'TS'],
      ['settings.ini', 'config', 'INI'], ['build.ps1', 'script', 'PS1'], ['工具.exe', 'executable', 'EXE'],
      ['系统.iso', 'disk', 'ISO'], ['数据.sqlite', 'database', 'SQLI'], ['字体.ttf', 'font', 'TTF'],
      ['快捷方式.lnk', 'shortcut', 'LNK'], ['资料.zip', 'folder', ''], ['样本.customextension', 'file', 'CUST'],
    ];
    const appearances = new Map();
    for (const [index, [name, kind, badge]] of iconCases.entries()) {
      await results.evaluate((element, top) => {element.scrollTop = top;}, index * 64);
      await results.getByRole('option').filter({has: page.getByText(name, {exact: true})}).click();
      appearances.set(kind, await assertFileIcon(kind, badge));
    }
    assert.ok(new Set([...appearances.values()].map(icon => icon.color)).size >= 7, 'file types must have distinct colors');
    assert.equal(new Set(['log', 'data', 'file'].map(kind => appearances.get(kind).shape)).size, 3, 'log, JSON and generic files must have distinct shapes');
    await page.getByRole('combobox', {name: '列表密度'}).selectOption('comfortable');
    await results.getByRole('option', {name: /MM_WETYPE_20261216/}).click();
    await assertFileIcon('log', 'XLOG');
    await page.screenshot({path: resolve(output, `${profile.name}-file-icons-regular.png`)});
    await page.getByRole('combobox', {name: '列表密度'}).selectOption('compact');
    await assertFileIcon('log', 'XLOG');
    console.log(`PASS ${profile.name}: file type shapes, colors, badges, fallback and list/detail consistency across virtual scrolling`);

    await page.getByRole('button', {name: '打开设置', exact: true}).click();
    await page.getByRole('button', {name: '跟随系统', exact: true}).waitFor();
    const generalSection = page.locator('.settings-section[aria-labelledby="settings-general-title"]');
    const everythingPath = generalSection.getByRole('textbox', {name: 'Everything 程序路径', exact: true});
    assert.equal(await everythingPath.count(), 1);
    assert.equal(await generalSection.getByText('自动检查更新', {exact: true}).count(), 0);
    assert.equal(await generalSection.getByText('手动检查更新', {exact: true}).count(), 0);
    assert.equal(await generalSection.locator('small').count(), 0);
    const themeTip = generalSection.getByRole('button', {name: '主题说明', exact: true});
    assert.equal(await themeTip.count(), 1);
    await themeTip.hover();
    await page.getByRole('tooltip').waitFor();
    assert.equal(await page.getByRole('tooltip').innerText(), '选择亮色、暗色，或随 Windows 系统主题自动切换');
    const tipBox = await page.getByRole('tooltip').boundingBox();
    assert.ok(tipBox.x >= 0 && tipBox.x + tipBox.width <= profile.width);
    assert.ok(tipBox.y >= 0 && tipBox.y + tipBox.height <= profile.height);
    await page.screenshot({path: resolve(output, `${profile.name}-settings-tip.png`)});
    await page.keyboard.press('Escape'); await page.getByRole('tooltip').waitFor({state: 'detached'});
    await page.getByRole('button', {name: '跟随系统', exact: true}).waitFor();
    await themeTip.focus(); await page.keyboard.press('Escape');
    await page.getByRole('tooltip').waitFor({state: 'detached'});
    await page.getByRole('button', {name: '跟随系统', exact: true}).waitFor();
    await page.getByRole('button', {name: '常规', exact: true}).focus();
    await themeTip.focus(); await page.getByRole('tooltip').waitFor();
    await page.getByRole('button', {name: '常规', exact: true}).focus();
    await page.mouse.move(0, 0); await page.getByRole('tooltip').waitFor({state: 'detached'});
    const previousFileSettings = await page.evaluate(() => structuredClone(window.__uiFixture.settings.file_search));
    await everythingPath.fill('"E:\\Tools with spaces\\Everything.exe"');
    await generalSection.getByRole('button', {name: '保存 Everything 路径', exact: true}).click();
    await page.locator('.settings-status.success').waitFor();
    assert.equal(await everythingPath.inputValue(), 'E:\\Tools with spaces\\Everything.exe');
    assert.deepEqual(await page.evaluate(() => window.__uiFixture.settings.file_search), {...previousFileSettings, everything_path: 'E:\\Tools with spaces\\Everything.exe'});
    await generalSection.getByRole('button', {name: '选择 Everything 程序', exact: true}).click();
    await page.locator('.settings-status.success').waitFor();
    assert.equal(await everythingPath.inputValue(), 'D:\\Portable Tools\\Everything\\Everything.exe');
    await everythingPath.fill('D:\\Tools\\Other.exe');
    await generalSection.getByRole('button', {name: '保存 Everything 路径', exact: true}).click();
    await page.locator('.settings-status.error').waitFor();
    assert.equal(await everythingPath.inputValue(), 'D:\\Portable Tools\\Everything\\Everything.exe');
    await page.evaluate(() => {window.__uiFixture.failFileSettings = true;});
    await everythingPath.fill('F:\\Everything\\Everything.exe');
    await generalSection.getByRole('button', {name: '保存 Everything 路径', exact: true}).click();
    await page.locator('.settings-status.error').waitFor();
    assert.equal(await everythingPath.inputValue(), 'D:\\Portable Tools\\Everything\\Everything.exe');
    await page.evaluate(() => {window.__uiFixture.failFileSettings = false;});
    const fileSettingsCalls = await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'update_file_search_settings').length);
    await page.evaluate(() => {window.__uiFixture.selectedEverythingPath = null;});
    await generalSection.getByRole('button', {name: '选择 Everything 程序', exact: true}).click();
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'update_file_search_settings').length), fileSettingsCalls);
    await generalSection.getByRole('button', {name: '自动检测 Everything', exact: true}).click();
    await page.locator('.settings-status.success').waitFor();
    assert.equal(await everythingPath.inputValue(), '');
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.file_search.everything_path), null);
    await page.evaluate(() => {window.__uiFixture.selectedEverythingPath = 'D:\\Portable Tools\\Everything\\Everything.exe';});
    await generalSection.getByRole('button', {name: '选择 Everything 程序', exact: true}).click();
    await page.locator('.settings-status.success').waitFor();
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), profile.colorScheme);
    await page.evaluate(() => {window.__uiFixture.failSave = true; window.__uiFixture.delaySave = 120;});
    await page.getByRole('button', {name: '亮色', exact: true}).click();
    await page.waitForFunction(() => document.querySelector('.settings-list').disabled);
    await page.locator('.settings-status.error').waitFor();
    assert.equal(await page.getByRole('button', {name: '跟随系统', exact: true}).getAttribute('aria-pressed'), 'true');
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), profile.colorScheme);
    await page.evaluate(() => {window.__uiFixture.failSave = false;});
    await page.getByRole('button', {name: '重试保存', exact: true}).click(); await page.locator('.settings-status.success').waitFor();
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), 'light');
    await page.getByRole('button', {name: '跟随系统', exact: true}).click(); await page.locator('.settings-status.success').waitFor();
    await page.emulateMedia({colorScheme: profile.colorScheme === 'light' ? 'dark' : 'light'});
    await page.waitForFunction(color => document.documentElement.dataset.theme === color, profile.colorScheme === 'light' ? 'dark' : 'light');
    await page.emulateMedia({colorScheme: profile.colorScheme});
    await page.waitForFunction(color => document.documentElement.dataset.theme === color, profile.colorScheme);
    await page.getByRole('button', {name: '外观', exact: true}).click();
    const transparency = page.getByRole('slider', {name: '透明度', exact: true});
    const blur = page.getByRole('slider', {name: '背景模糊', exact: true});
    const motion = page.getByRole('checkbox', {name: /界面动效/});
    assert.equal(await transparency.inputValue(), '50');
    assert.equal(await blur.inputValue(), '24');
    assert.equal(await motion.isChecked(), true);
    const beforeGlassSave = await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'update_settings').length);
    await transparency.fill('65');
    assert.equal(await page.evaluate(() => document.documentElement.style.getPropertyValue('--glass-opacity')), '0.35');
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'update_settings').length), beforeGlassSave, 'dragging should preview without writing each frame');
    await transparency.dispatchEvent('pointerup');
    await page.locator('.settings-status.success').waitFor();
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.appearance.transparency), 65);
    await blur.focus(); await page.keyboard.press('Home');
    await page.locator('.settings-status.success').waitFor();
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.appearance.blur), 0, 'keyboard slider changes must persist');
    await motion.click(); await page.locator('.settings-status.success').waitFor();
    assert.equal(await page.evaluate(() => document.documentElement.dataset.motion), 'false');
    assert.equal(await page.locator('.app-shell').evaluate(element => getComputedStyle(element).animationName), 'none');
    await page.getByRole('button', {name: '恢复默认', exact: true}).click();
    await page.locator('.settings-status.success').waitFor();
    await page.emulateMedia({reducedMotion: 'reduce'});
    assert.equal(await page.locator('.app-shell').evaluate(element => getComputedStyle(element).animationName), 'none');
    await page.emulateMedia({reducedMotion: 'no-preference'});
    await page.evaluate(() => {window.__uiFixture.failSave = true;});
    await transparency.fill('75'); await transparency.dispatchEvent('pointerup');
    await page.locator('.settings-status.error').waitFor();
    assert.equal(await transparency.inputValue(), '50');
    assert.equal(await page.evaluate(() => document.documentElement.style.getPropertyValue('--glass-opacity')), '0.5', 'failed saves must restore the material as well as the slider');
    await page.evaluate(() => {window.__uiFixture.failSave = false;});
    await page.getByRole('button', {name: '重试保存', exact: true}).click();
    await page.locator('.settings-status.success').waitFor();
    await page.getByRole('button', {name: '返回上一页', exact: true}).click();
    await page.getByRole('button', {name: '打开设置', exact: true}).click();
    await page.getByRole('button', {name: '外观', exact: true}).click();
    await page.waitForFunction(() => document.querySelector('input[aria-label="透明度"]').value === '75');
    assert.equal(await page.evaluate(() => document.documentElement.style.getPropertyValue('--glass-opacity')), '0.25');
    await page.getByRole('button', {name: '恢复默认', exact: true}).click();
    await page.locator('.settings-status.success').waitFor();
    assert.deepEqual(await page.evaluate(() => window.__uiFixture.settings.appearance), {theme: 'glass', transparency: 50, blur: 24, motion: true});
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth));
    await page.screenshot({path: resolve(output, `${profile.name}-settings-appearance.png`)});
    await page.getByRole('button', {name: '常规', exact: true}).click();
    await page.screenshot({path: resolve(output, `${profile.name}-settings.png`)});
    await page.getByRole('button', {name: '记录规则', exact: true}).click();
    await page.evaluate(() => {window.__uiFixture.failSave = true;});
    const recording = page.getByRole('checkbox', {name: /记录剪贴板/});
    await recording.click(); await page.locator('.settings-status.error').waitFor();
    assert.equal(await recording.isChecked(), true);
    const capacity = page.getByRole('combobox', {name: /最大历史条数/});
    await capacity.selectOption('5000'); await page.locator('.settings-status.error').waitFor();
    assert.equal(await capacity.inputValue(), '10000');
    await page.evaluate(() => {window.__uiFixture.failSave = false;});
    await page.getByRole('button', {name: '常规', exact: true}).click();
    await page.evaluate(() => {window.__uiFixture.failSave = true; window.__uiFixture.partialSave = true;});
    await page.getByRole('button', {name: '暗色', exact: true}).click(); await page.locator('.settings-status.error').waitFor();
    assert.equal(await page.getByRole('button', {name: '暗色', exact: true}).getAttribute('aria-pressed'), 'true');
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), 'dark');
    await page.evaluate(() => {window.__uiFixture.failSave = false; window.__uiFixture.partialSave = false;});
    await page.getByRole('button', {name: '常规', exact: true}).focus();
    await page.keyboard.press('Tab');
    assert.equal(await page.evaluate(() => document.activeElement?.textContent), '外观');
    assert.equal(await page.evaluate(() => getComputedStyle(document.activeElement).outlineWidth), '2px');
    await page.keyboard.press('Enter');
    assert.equal(await page.getByRole('button', {name: '外观', exact: true}).getAttribute('aria-pressed'), 'true');
    await page.keyboard.press('Tab');
    assert.equal(await page.evaluate(() => document.activeElement?.textContent), '记录规则');
    assert.equal(await page.evaluate(() => getComputedStyle(document.activeElement).outlineWidth), '2px');
    await page.keyboard.press('Enter');
    assert.equal(await page.getByRole('button', {name: '记录规则', exact: true}).getAttribute('aria-pressed'), 'true');
    for (const [name, text] of [['记录规则', '最大历史条数'], ['快捷键', '全局快捷键'], ['备份与存储', '导出备份'], ['诊断与关于', '运行日志']]) {
      await page.getByRole('button', {name, exact: true}).click();
      await page.locator('.settings-section:not([hidden])').getByText(text, {exact: true}).first().waitFor();
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth));
      const visibleSection = page.locator('.settings-section:not([hidden])');
      const tipNames = name === '记录规则' ? ['记录剪贴板', '最大历史条数', '最长保存时间', '清空历史'] : name === '快捷键' ? ['全局快捷键', '文件搜索快捷键', '选择并粘贴', '隐藏窗口', '上下导航'] : name === '备份与存储' ? ['导出备份', '导入备份'] : ['自动检查更新', '手动检查更新'];
      assert.equal(await visibleSection.locator('small').count(), name === '备份与存储' ? 2 : name === '诊断与关于' ? 4 : 0);
      for (const tipName of tipNames) {
        await visibleSection.getByRole('button', {name: `${tipName}说明`, exact: true}).hover();
        await page.getByRole('tooltip').waitFor();
        assert.ok((await page.getByRole('tooltip').innerText()).trim().length > 0);
        await page.mouse.move(0, 0); await page.getByRole('tooltip').waitFor({state: 'detached'});
      }
      if (name === '记录规则') {
        const saveCalls = await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'update_settings').length);
        const checked = await visibleSection.getByRole('checkbox', {name: /记录剪贴板/}).isChecked();
        await visibleSection.getByRole('button', {name: '记录剪贴板说明', exact: true}).click();
        await page.getByRole('tooltip').waitFor();
        assert.equal(await visibleSection.getByRole('checkbox', {name: /记录剪贴板/}).isChecked(), checked);
        assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'update_settings').length), saveCalls);
        await page.keyboard.press('Escape'); await page.getByRole('tooltip').waitFor({state: 'detached'});
      }
    }
    const aboutSection = page.locator('.settings-section[aria-labelledby="settings-about-title"]');
    await aboutSection.getByText(`v${manifest.version} · MIT License`, {exact: true}).waitFor();
    await aboutSection.getByText('自动检查更新', {exact: true}).waitFor();
    await aboutSection.getByText('手动检查更新', {exact: true}).waitFor();
    const automaticUpdate = aboutSection.getByRole('checkbox', {name: /自动检查更新/});
    await automaticUpdate.click(); await page.locator('.settings-status.success').waitFor();
    assert.equal(await automaticUpdate.isChecked(), true);
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.auto_update_enabled), true);
    await page.getByRole('button', {name: '常规', exact: true}).click();
    await page.getByRole('button', {name: '诊断与关于', exact: true}).click();
    assert.equal(await automaticUpdate.isChecked(), true);
    const updateDialog = new Promise(resolveDialog => page.once('dialog', async dialog => {const message = dialog.message(); await dialog.accept(); resolveDialog(message);}));
    await aboutSection.getByRole('button', {name: '检查', exact: true}).click();
    assert.ok((await updateDialog).includes(`当前已是最新版本（v${manifest.version}）`));
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'check_update').length), 2, 'both About checks must reach the backend');
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'install_update').length), 0);
    await page.screenshot({path: resolve(output, `${profile.name}-settings-about.png`)});
    await page.getByRole('button', {name: '快捷键', exact: true}).click();
    await page.getByRole('button', {name: '修改文件搜索快捷键', exact: true}).click();
    await page.locator('.shortcut-capture.capturing[data-ready="true"]').waitFor();
    await page.keyboard.press('Control+Shift+V');
    await page.getByRole('button', {name: '保存文件搜索快捷键', exact: true}).click();
    await page.locator('.settings-status.error').waitFor();
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.file_search_shortcut), 'Ctrl+Shift+F');
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.global_shortcut), 'Ctrl+Shift+V');
    await page.locator('.shortcut-capture.capturing').focus();
    await page.keyboard.press('Control+Alt+F');
    await page.getByRole('button', {name: '保存文件搜索快捷键', exact: true}).click();
    await page.locator('.settings-status.success').waitFor();
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.file_search_shortcut), 'Ctrl+Alt+F');
    await page.getByRole('button', {name: '修改文件搜索快捷键', exact: true}).click();
    await page.locator('.shortcut-capture.capturing[data-ready="true"]').waitFor();
    await page.keyboard.press('Alt+Space');
    await page.keyboard.press('Enter');
    await page.locator('.shortcut-capture.capturing').waitFor({state: 'detached'});
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.file_search_shortcut), 'Alt+Space');
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.global_shortcut), 'Ctrl+Shift+V', 'Enter saved to the wrong workspace');
    await page.getByRole('button', {name: '修改文件搜索快捷键', exact: true}).click();
    await page.locator('.shortcut-capture.capturing[data-ready="true"]').waitFor();
    await page.keyboard.press('Control');
    await page.keyboard.press('Control');
    await page.locator('.shortcut-capture.capturing').getByText('Ctrl 双击', {exact: true}).waitFor();
    await page.keyboard.press('Enter');
    await page.locator('.shortcut-capture.capturing').waitFor({state: 'detached'});
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.file_search_shortcut), 'Ctrl+Ctrl');
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.global_shortcut), 'Ctrl+Shift+V');
    await page.waitForFunction(() => window.__uiFixture.captureTarget === null);
    // The native hook can deliver Alt+Space without a DOM keydown (Windows menu interception).
    await page.getByRole('button', {name: '修改', exact: true}).click();
    await page.locator('.shortcut-capture.capturing[data-ready="true"]').waitFor();
    await page.evaluate(() => {
      const listener = window.__uiFixture.listeners['shortcut-captured'];
      window[`_${listener.handler}`]({event: 'shortcut-captured', id: listener.id, payload: {target: 'clipboard', shortcut: 'Alt+Space'}});
    });
    await page.locator('.shortcut-capture.capturing').getByText('Alt+Space', {exact: true}).waitFor();
    await page.keyboard.press('Enter');
    await page.locator('.shortcut-capture.capturing').waitFor({state: 'detached'});
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.global_shortcut), 'Alt+Space');
    await page.getByRole('button', {name: '修改', exact: true}).click();
    await page.locator('.shortcut-capture.capturing[data-ready="true"]').waitFor();
    await page.keyboard.press('Control'); await page.keyboard.press('Control');
    await page.keyboard.press('Enter');
    await page.locator('.settings-status.error').waitFor();
    assert.equal(await page.evaluate(() => window.__uiFixture.settings.global_shortcut), 'Alt+Space', 'conflict discarded the old shortcut');
    await page.locator('.shortcut-capture.capturing').focus();
    await page.keyboard.press('Escape');
    await page.locator('.shortcut-capture.capturing').waitFor({state: 'detached'});
    await page.waitForFunction(() => window.__uiFixture.captureTarget === null);
    await page.screenshot({path: resolve(output, `${profile.name}-settings-shortcuts.png`)});
    await page.getByRole('button', {name: '修改', exact: true}).click();
    await page.locator('.shortcut-capture.capturing').waitFor();
    await page.getByRole('button', {name: '常规', exact: true}).click();
    await page.waitForFunction(() => window.__uiFixture.captureTarget === null);
    await page.keyboard.press('Escape');
    await page.getByRole('button', {name: '剪贴板', exact: true}).waitFor();
    await page.getByRole('button', {name: '打开设置', exact: true}).click();
    await page.evaluate(() => window.__uiFixture.emit('open-file-search'));
    await page.getByRole('textbox', {name: '搜索本机文件'}).waitFor();
    assert.equal(await page.locator('.settings-shell').count(), 0);
    await page.getByRole('button', {name: '打开设置', exact: true}).focus();
    await page.evaluate(() => window.__uiFixture.emit('open-file-search'));
    await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === '搜索本机文件');
    await page.evaluate(() => window.__uiFixture.emit('open-clipboard'));
    await page.getByRole('textbox', {name: '搜索剪贴板记录'}).waitFor();
    await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === '搜索剪贴板记录');
    assert.equal(await page.getByRole('button', {name: '剪贴板', exact: true}).getAttribute('aria-pressed'), 'true');
    assert.equal(errors.length, 0, errors.join('\n'));
    await page.evaluate(() => {window.__uiFixture.visible = false; window.__uiFixture.emit('tauri://blur');});
    await page.waitForTimeout(150);
    const beforeHiddenEvents = await page.evaluate(() => window.__uiFixture.calls.filter(call => ['search_items', 'get_item_detail'].includes(call.command)).length);
    await page.evaluate(() => {for (let i = 0; i < 5; i++) window.__uiFixture.emit('clipboard-changed');});
    await page.waitForTimeout(250);
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => ['search_items', 'get_item_detail'].includes(call.command)).length), beforeHiddenEvents, 'hidden window must defer clipboard reads');
    const beforeReopen = await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'search_items').length);
    await page.evaluate(() => {window.__uiFixture.visible = true; window.__uiFixture.emit('open-clipboard');});
    await page.waitForTimeout(250);
    assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'search_items').length), beforeReopen + 1, 'reopening must coalesce hidden changes into one refresh');
    console.log(`PASS ${profile.name}: settings navigation, save failure/retry, follow-system theme and no runtime errors`);
    await page.goto(`${base}/?aux=sticker#sticker-fixture`,{waitUntil:'domcontentloaded'});
    await page.getByText('独立窗口参考文字',{exact:true}).waitFor();
    await page.waitForFunction(color=>document.documentElement.dataset.theme===color,profile.colorScheme);
    assert.equal(await page.evaluate(()=>window.__uiFixture.calls.filter(c=>c.command==='search_items').length),0,'sticker must not mount main history listeners');
    await page.getByRole('slider',{name:'透明度',exact:true}).press('ArrowLeft');
    await page.waitForFunction(()=>window.__uiFixture.calls.some(c=>c.command==='set_sticker_options'&&c.args.opacity<1));
    await page.getByRole('button',{name:'临时穿透',exact:true}).click();
    await page.waitForFunction(()=>window.__uiFixture.calls.some(c=>c.command==='set_sticker_options'&&c.args.passthrough===true));
    await page.screenshot({path:resolve(output,`${profile.name}-sticker.png`)});
    await page.goto(`${base}/?aux=dock#dock`,{waitUntil:'domcontentloaded'});
    await page.getByRole('button',{name:'剪贴板',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__uiFixture.calls.filter(c=>c.command==='open_from_dock').length),1);
    assert.equal(await page.evaluate(()=>window.__uiFixture.calls.filter(c=>c.command==='search_items').length),0,'dock must not mount main history listeners');
    assert.deepEqual(errors,[]);
    console.log(`PASS ${profile.name}: independent sticker/dock routes, theme and window control requests`);
    await context.close();
  }
  console.log(`UI verification passed. Screenshots: ${output}`);
} catch (error) {
  const page = browser?.contexts().slice(-1)[0]?.pages().slice(-1)[0];
  if (page) {
    await page.screenshot({path: resolve(output, 'failure.png')}).catch(() => {});
    console.error('Page:', await page.locator('body').innerText().catch(() => 'unavailable'));
  }
  throw error;
} finally {
  await browser?.close();
  await new Promise(done => server.close(done));
}
