// File appearance is independent of search filters and content preview support.
const GROUPS = [
  ['word', 'Word 文档', 'doc docx docm dot dotx dotm odt rtf'],
  ['spreadsheet', '表格文件', 'xls xlsx xlsm xlsb xlt xltx xltm ods csv tsv'],
  ['presentation', '演示文稿', 'ppt pptx pptm pps ppsx ppsm pot potx potm odp'],
  ['pdf', 'PDF 文档', 'pdf'],
  ['text', '文本文件', 'txt text'],
  ['log', '日志文件', 'log xlog'],
  ['markdown', 'Markdown 文档', 'md markdown mdx'],
  ['image', '图片文件', 'png jpg jpeg jpe bmp gif webp svg ico tiff tif avif heic heif raw cr2 nef psd ai eps'],
  ['audio', '音频文件', 'mp3 wav flac aac m4a ogg opus wma aiff mid midi'],
  ['video', '视频文件', 'mp4 mkv mov avi wmv webm m4v mpeg mpg flv'],
  ['archive', '压缩文件', 'zip rar 7z gz tar tgz bz2 xz zst cab'],
  ['code', '代码文件', 'js jsx ts tsx mjs cjs html htm css scss sass less rs c h cpp hpp cc cs java kt swift go rb php vue svelte sql'],
  ['data', '数据文件', 'json jsonc jsonl ndjson xml yaml yml toml'],
  ['config', '配置文件', 'ini cfg conf config env properties reg'],
  ['script', '脚本文件', 'py pyw ps1 psm1 psd1 bat cmd sh bash zsh fish lua vbs ahk'],
  ['executable', '程序文件', 'exe msi msix appx apk app dll sys'],
  ['disk', '磁盘映像', 'iso img vhd vhdx vmdk dmg'],
  ['database', '数据库文件', 'db sqlite sqlite3 mdb accdb'],
  ['font', '字体文件', 'ttf otf woff woff2 eot'],
  ['shortcut', '快捷方式', 'lnk url webloc'],
];
const TYPES = new Map(GROUPS.flatMap(([kind, label, extensions]) =>
  extensions.split(' ').map(extension => [extension, {kind, label}]),
));
const CONFIG_NAMES = new Set(['.env', '.gitignore', '.gitattributes', '.editorconfig', '.npmrc']);

export function fileIconDescriptor({name = '', extension = '', isDirectory = false}) {
  if (isDirectory) return {kind: 'folder', label: '文件夹', extension: '', badge: ''};
  const basename = name.split(/[\\/]/).pop() ?? '';
  let suffix = extension.trim().replace(/^\.+/, '').toLowerCase();
  if (!suffix) {
    const dot = basename.lastIndexOf('.');
    if (dot > 0) suffix = basename.slice(dot + 1).toLowerCase();
  }
  const type = CONFIG_NAMES.has(basename.toLowerCase())
    ? {kind: 'config', label: '配置文件'} : TYPES.get(suffix) ?? {kind: 'file', label: '文件'};
  const badge = Array.from(suffix.toUpperCase()).slice(0, 4).join('');
  return {...type, extension: suffix, badge};
}
