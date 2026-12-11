# Drag-Drop Repair Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Restore HTML5 drag-and-drop in the Windows Tauri application and allow direct reordering of visible navigation tabs while keeping “全部” fixed first.

**Architecture:** Keep the existing native HTML5 drag handlers and persistence APIs. Disable Tauri's conflicting native drag-drop handler, move navigation ordering into a tested pure model function, and reuse that function from both the top navigation tabs and the navigation configuration panel.

**Tech Stack:** Tauri 2, React 18, TypeScript, Node test runner, Vite

---

## File Map

- Create `scripts/tauri-config.test.mjs`: regression test for the Windows HTML5 drag-drop prerequisite.
- Modify `src-tauri/tauri.conf.json`: disable Tauri's native webview drag-drop handler.
- Modify `src/lib/clipboard-model.js`: add the navigation reordering pure function.
- Modify `src/lib/clipboard-model.d.ts`: expose the new function to TypeScript.
- Modify `src/lib/clipboard-model.test.js`: cover navigation ordering rules.
- Modify `src/App.tsx`: reuse the model function and add drag handlers to top navigation tabs.
- Modify `src/styles.css`: provide grab/dragging feedback for draggable navigation tabs.

### Task 1: Tauri Drag-Drop Configuration

**Files:**
- Create: `scripts/tauri-config.test.mjs`
- Modify: `src-tauri/tauri.conf.json:14-22`

- [ ] **Step 1: Write the failing configuration test**

```js
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('Windows webview disables Tauri drag-drop so HTML5 drag events work', async () => {
  const config = JSON.parse(await readFile(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8'));
  assert.equal(config.app.windows[0].dragDropEnabled, false);
});
```

- [ ] **Step 2: Run the test and verify RED**

Run: `node --test scripts/tauri-config.test.mjs`

Expected: FAIL because `dragDropEnabled` is currently `undefined`.

- [ ] **Step 3: Add the minimal Tauri configuration**

Add to the primary window object:

```json
"dragDropEnabled": false
```

- [ ] **Step 4: Run the test and verify GREEN**

Run: `node --test scripts/tauri-config.test.mjs`

Expected: PASS.

### Task 2: Shared Navigation Ordering Model

**Files:**
- Modify: `src/lib/clipboard-model.js:68-86`
- Modify: `src/lib/clipboard-model.d.ts`
- Modify: `src/lib/clipboard-model.test.js:95-101`

- [ ] **Step 1: Write failing navigation ordering tests**

Import `reorderNavFiltersByDrag` and add tests proving:

```js
test('reorderNavFiltersByDrag moves a filter after its drop target', () => {
  assert.deepEqual(
    reorderNavFiltersByDrag(['all', 'favorites', 'text', 'image'], 'favorites', 'image'),
    ['all', 'text', 'image', 'favorites'],
  );
});

test('reorderNavFiltersByDrag keeps all first and rejects invalid drags', () => {
  const order = ['all', 'favorites', 'text', 'image'];
  assert.deepEqual(reorderNavFiltersByDrag(order, 'image', 'all'), ['all', 'image', 'favorites', 'text']);
  assert.deepEqual(reorderNavFiltersByDrag(order, 'all', 'text'), order);
  assert.deepEqual(reorderNavFiltersByDrag(order, 'missing', 'text'), order);
  assert.deepEqual(reorderNavFiltersByDrag(order, 'text', 'text'), order);
});
```

- [ ] **Step 2: Run the model tests and verify RED**

Run: `node --test src/lib/clipboard-model.test.js`

Expected: FAIL because the export does not exist.

- [ ] **Step 3: Implement the minimal pure function**

```js
export function reorderNavFiltersByDrag(keys, draggedKey, targetKey) {
  if (!draggedKey || !targetKey || draggedKey === 'all' || draggedKey === targetKey) return keys;
  if (!keys.includes(draggedKey) || !keys.includes(targetKey)) return keys;

  const nextKeys = keys.filter((key) => key !== draggedKey);
  const targetIndex = nextKeys.indexOf(targetKey);
  nextKeys.splice(targetIndex + 1, 0, draggedKey);
  return nextKeys;
}
```

Add the matching declaration:

```ts
export function reorderNavFiltersByDrag(keys: string[], draggedKey: string, targetKey: string): string[];
```

- [ ] **Step 4: Run the model tests and verify GREEN**

Run: `node --test src/lib/clipboard-model.test.js`

Expected: PASS.

### Task 3: Connect Both Navigation Surfaces

**Files:**
- Modify: `src/App.tsx:21,701-734,816-825,865-890`
- Modify: `src/styles.css:264-286,925-960`

- [ ] **Step 1: Import and reuse the tested model function**

Import `reorderNavFiltersByDrag`. Replace the inline splice logic in `handleNavFilterReorder` with the pure function. If it returns an unchanged sequence, clear drag state and return without persisting.

- [ ] **Step 2: Make top navigation tabs draggable**

For every visible filter:

- Set `draggable={filter.key !== 'all'}`.
- Set `draggingFilterKey` and `dataTransfer` in `onDragStart`.
- Call `preventDefault()` and set `dropEffect = 'move'` in `onDragOver` when another filter is being dragged.
- Call `handleNavFilterReorder(filter.key)` in `onDrop`.
- Clear drag state in `onDragEnd`.
- Add a `dragging` class while the tab is the drag source.
- Keep click filtering unchanged and never allow “全部” to be the drag source.

- [ ] **Step 3: Allow “全部” to be a drop target in the configuration panel**

Keep “全部” non-draggable, but allow other filters to be dropped on it. The shared model then inserts the dragged filter immediately after “全部”, enabling movement to the first configurable position.

- [ ] **Step 4: Add minimal drag feedback styles**

```css
.filter-chip[draggable="true"] {
  cursor: grab;
}

.filter-chip[draggable="true"]:active,
.filter-chip.dragging {
  cursor: grabbing;
}

.filter-chip.dragging {
  opacity: 0.45;
  border-style: dashed;
}
```

- [ ] **Step 5: Run focused verification**

Run:

```powershell
node --test scripts/tauri-config.test.mjs src/lib/clipboard-model.test.js
npm run typecheck
```

Expected: all tests PASS and TypeScript exits with code 0.

### Task 4: Full Regression Verification

**Files:**
- Verify only; no planned source changes.

- [ ] **Step 1: Run the complete frontend suite**

Run: `npm test`

Expected: all tests PASS with zero failures.

- [ ] **Step 2: Build the production frontend**

Run: `npm run build`

Expected: TypeScript and Vite build exit with code 0.

- [ ] **Step 3: Validate the Tauri configuration**

Run: `npx tauri build --debug --no-bundle`

Expected: Tauri accepts `dragDropEnabled` and the debug application build exits with code 0.

- [ ] **Step 4: Inspect the final diff**

Run: `git diff --check` and `git diff -- src-tauri/tauri.conf.json src/App.tsx src/styles.css src/lib/clipboard-model.js src/lib/clipboard-model.d.ts src/lib/clipboard-model.test.js scripts/tauri-config.test.mjs`

Expected: no whitespace errors and only drag-drop-related changes.

- [ ] **Step 5: Manual Windows acceptance**

Launch the Tauri application and confirm:

- History records reorder in “全部”.
- Favorite records reorder in “收藏”.
- Visible top navigation tabs reorder directly and persist after restart.
- Navigation configuration panel still reorders filters.
- “全部” remains first and cannot be dragged.
- Clicking records and filters retains the existing paste/filter behavior.
