import type {ProductivitySettings} from '../features/productivity/types';
export function numberPasteIndex(event: {key:string;ctrlKey?:boolean;altKey?:boolean;shiftKey?:boolean;metaKey?:boolean}):number|null;
export function structuredQuery(query:string,filters:Record<string,string>):string;
export function maskPreview(value:string,enabled:boolean):string;
export function windowLifecycle(visible:boolean,idleMs:number):'active'|'hidden'|'reclaim';
export type ContentAction={kind:string;label:string;value:string};
export function contentActions(content:string):ContentAction[];
export function applyProductivityOptions(options?:Partial<ProductivitySettings>):void;
