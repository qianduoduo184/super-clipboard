import {AppWindow, Braces, Database, Disc3, File, FileArchive, FileAudio, FileCode2, FileImage, FileSpreadsheet, FileText, FileType, FileVideo, Folder, Link2, Presentation, ScrollText, Settings2, Terminal, type LucideIcon} from 'lucide-react';
import {fileIconDescriptor, type FileIconKind} from '../../lib/file-icon-model';
import type {FileResult} from './types';

const ICONS: Record<FileIconKind, LucideIcon> = {
  folder: Folder, word: FileText, spreadsheet: FileSpreadsheet, presentation: Presentation,
  pdf: FileText, text: FileText, log: ScrollText, markdown: FileText, image: FileImage,
  audio: FileAudio, video: FileVideo, archive: FileArchive, code: FileCode2, data: Braces,
  config: Settings2, script: Terminal, executable: AppWindow, disk: Disc3,
  database: Database, font: FileType, shortcut: Link2, file: File,
};

export default function FileIcon({file}: {file: FileResult}) {
  const {kind, label, extension, badge} = fileIconDescriptor(file);
  const Icon = ICONS[kind];
  const description = extension ? `${label}（${extension.toUpperCase()}）` : label;
  return <span className={`file-type-icon${badge ? ' has-badge' : ''}`} data-file-icon={kind} role="img" aria-label={description} title={description}>
    <Icon size={28} strokeWidth={1.7} aria-hidden="true" />
    {badge && <span className="file-type-badge" aria-hidden="true">{badge}</span>}
  </span>;
}
