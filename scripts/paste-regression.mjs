import assert from 'node:assert/strict';

export async function verifyPasteRegression(page, profile) {
  const search = page.getByRole('textbox', {name: '搜索剪贴板记录'});
  const count = () => page.evaluate(() => window.__uiFixture.calls.filter(call => ['paste_item', 'batch_paste_items'].includes(call.command)).length);
  const reset = async () => {
    await page.evaluate(() => {
      const state = window.__uiFixture;
      state.calls = [];
      state.deferPaste = true;
      state.pendingPaste = [];
      state.failPaste = null;
      state.visible = true;
      state.emit('main-window-visibility', true);
    });
    assert.equal(await search.inputValue(), '', 'paste regression uses an empty search');
    await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).waitFor();
    await search.focus();
  };
  const settle = async (failure = null) => {
    await page.evaluate(failure => {
      for (const pending of window.__uiFixture.pendingPaste.splice(0)) pending(failure);
    }, failure);
    await page.waitForTimeout(80);
  };

  await reset();
  await page.evaluate(() => {
    const search = document.querySelector('[aria-label="搜索剪贴板记录"]');
    search.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));
    for (let i = 0; i < 12; i++) search.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', repeat: true, bubbles: true, cancelable: true}));
    document.querySelector('.detail-actions .primary-action').click();
  });
  await page.waitForFunction(() => window.__uiFixture.pendingPaste.length > 0);
  assert.equal(await count(), 1, 'held Enter and a concurrent click must submit one paste');
  await settle('回归：粘贴失败');
  await page.getByText('回归：粘贴失败', {exact: true}).waitFor();
  await page.evaluate(() => document.querySelector('[aria-label="搜索剪贴板记录"]').dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', repeat: true, bubbles: true, cancelable: true})));
  await page.waitForTimeout(80);
  assert.equal(await count(), 1, 'held Enter must not restart paste after a failed request');

  await reset();
  await search.press('Enter');
  await page.waitForFunction(() => window.__uiFixture.pendingPaste.length === 1);
  await search.press('Escape');
  await settle('回归：关闭后的迟到失败');
  assert.equal(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'show_main_window').length), 0, 'Escape must prevent an older failed paste from reopening the window');
  assert.equal(await page.evaluate(() => window.__uiFixture.visible), false);

  await reset();
  await search.press('Enter');
  await page.waitForFunction(() => window.__uiFixture.pendingPaste.length === 1);
  await page.evaluate(() => {
    const state = window.__uiFixture;
    state.visibilityRevision++;
    state.visible = false;
    state.emit('main-window-visibility', false);
  });
  await settle('回归：原生关闭后的迟到失败');
  assert.equal(await page.evaluate(() => window.__uiFixture.visible), false, 'native close must prevent stale restoration');

  await reset();
  await page.getByRole('button', {name: '粘贴记录：第一条文本记录', exact: true}).click({modifiers: ['Control']});
  await page.getByRole('button', {name: '粘贴记录：第二条文本记录', exact: true}).click({modifiers: ['Control']});
  await search.focus();
  await page.evaluate(() => {
    const search = document.querySelector('[aria-label="搜索剪贴板记录"]');
    search.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));
    search.dispatchEvent(new KeyboardEvent('keydown', {key: '1', code: 'Digit1', ctrlKey: true, bubbles: true, cancelable: true}));
  });
  await page.waitForFunction(() => window.__uiFixture.pendingPaste.length > 0);
  assert.equal(await count(), 1, 'single and batch paste must share one in-flight guard');
  await settle();
  await page.waitForFunction(() => document.querySelectorAll('.history-item input:checked').length === 0);
  assert.deepEqual(await page.evaluate(() => window.__uiFixture.calls.filter(call => call.command === 'plugin:window|set_focus')), [], 'failed paste restoration must use the guarded native show operation');
  await reset();
  await page.evaluate(() => {window.__uiFixture.deferPaste = false;});
  console.log(`PASS ${profile.name}: held keys, overlapping paste, Escape and native close during failure`);
}
