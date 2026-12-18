export type WorkspaceDensity = 'compact' | 'comfortable';
export type SearchFields = Partial<Record<'app' | 'tag' | 'note' | 'from' | 'to', string>>;
export const WORKSPACE_ROW_HEIGHTS: Record<WorkspaceDensity, number>;
export function workspaceRowHeight(density: WorkspaceDensity): number;
export function searchFields(query: string): SearchFields;
export function updateSearchFields(query: string, fields: SearchFields): string;
