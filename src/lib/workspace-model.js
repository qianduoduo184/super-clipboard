export const WORKSPACE_ROW_HEIGHTS = {compact: 64, comfortable: 80};

export function workspaceRowHeight(density) {
  return WORKSPACE_ROW_HEIGHTS[density] ?? WORKSPACE_ROW_HEIGHTS.compact;
}

// Keep unknown search syntax and quoted free text intact when a filter is edited.
export function searchFields(query) {
  const fields = {};
  for (const token of query.match(/(?:[^\s"]|"[^"]*")+/g) ?? []) {
    const match = token.match(/^(app|tag|note|from|to):(.*)$/);
    if (match) fields[match[1]] = match[2].replace(/^"|"$/g, '');
  }
  return fields;
}

export function updateSearchFields(query, fields) {
  const tokens = query.match(/(?:[^\s"]|"[^"]*")+/g) ?? [];
  const kept = tokens.filter(token => !Object.keys(fields).some(key => token.startsWith(`${key}:`)));
  for (const [key, value] of Object.entries(fields)) {
    const clean = value.trim().replaceAll('"', '');
    if (clean) kept.push(`${key}:"${clean}"`);
  }
  return kept.join(' ');
}
