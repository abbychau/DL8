// Fast unit test for chrome-extension/background.js (no Chrome/browser needed).
// Usage: node tests/test_extension.js
// Verifies that Chrome's startup replay of old download-history items is ignored and that a
// burst of fresh downloads trips the safety breaker instead of flooding DL8.
'use strict';

const fs = require('fs');
const path = require('path');
const vm = require('vm');
const assert = require('assert');

const CODE = fs.readFileSync(path.join(__dirname, '..', 'chrome-extension', 'background.js'), 'utf8');

function loadEnv(configGuard = true) {
  const listeners = {};
  const calls = { cancel: [], erase: [], download: [], native: [], storage: [] };
  let enabled = true;
  const chrome = {
    runtime: {
      lastError: null,
      onInstalled: { addListener() {} },
      onMessage: { addListener() {} },
      sendNativeMessage(host, msg, cb) {
        calls.native.push({ host, msg });
        if (msg && msg.action === 'config') {
          cb({ ok: true, chrome_burst_guard: configGuard });
        } else {
          cb({ ok: true, forwarded: true });
        }
      },
    },
    contextMenus: {
      onClicked: { addListener() {} },
      removeAll(cb) {
        if (cb) cb();
      },
      create() {},
    },
    storage: {
      local: {
        get(def, cb) {
          const val = { enabled };
          if (typeof def === 'object' && def) {
            for (const k of Object.keys(def)) if (!(k in val)) val[k] = def[k];
          }
          if (cb) {
            cb(val);
            return undefined;
          }
          return Promise.resolve(val);
        },
        set(obj, cb) {
          if (obj && 'enabled' in obj) enabled = obj.enabled;
          calls.storage.push(obj);
          if (cb) cb();
          return Promise.resolve();
        },
      },
    },
    downloads: {
      onCreated: { addListener(fn) { listeners.onCreated = fn; } },
      cancel(id) { calls.cancel.push(id); return Promise.resolve(); },
      erase(q) { calls.erase.push(q); return Promise.resolve(); },
      download(o) { calls.download.push(o); return Promise.resolve(1); },
    },
    action: { setBadgeText() {}, setBadgeBackgroundColor() {} },
  };
  const ctx = vm.createContext({ chrome, URL, Date, setTimeout, Promise, console });
  vm.runInContext(CODE, ctx);
  return { listeners, calls, isEnabled: () => enabled };
}

(async () => {
  const env = loadEnv();
  const onCreated = env.listeners.onCreated;
  assert.strictEqual(typeof onCreated, 'function', 'onCreated listener registered');

  // 1. Chrome startup replay: old completed download -> ignored, untouched.
  await onCreated({ id: 1, url: 'https://old.example/a.zip', state: 'complete', startTime: '2020-01-01T00:00:00.000Z' });
  // 2. Old interrupted download -> ignored.
  await onCreated({ id: 2, url: 'https://old.example/b.zip', state: 'interrupted', startTime: '2021-05-05T00:00:00.000Z' });
  // 3. Replayed item still marked in_progress but started long ago -> ignored.
  const oldIso = new Date(Date.now() - 3600 * 1000).toISOString();
  await onCreated({ id: 3, url: 'https://old.example/c.zip', state: 'in_progress', startTime: oldIso });
  assert.strictEqual(env.calls.cancel.length, 0, 'old history items must not be cancelled');
  assert.strictEqual(env.calls.native.length, 0, 'old history items must not be sent to DL8');
  assert.strictEqual(env.calls.download.length, 0, 'old history items must not be re-downloaded');

  // 4. A genuinely fresh, in-progress download is handed to DL8.
  const freshIso = new Date().toISOString();
  await onCreated({ id: 4, url: 'https://fresh.example/file.bin', state: 'in_progress', startTime: freshIso, filename: 'file.bin' });
  assert.deepStrictEqual(env.calls.cancel, [4], 'fresh download cancelled in Chrome');
  assert.strictEqual(env.calls.native.length, 1, 'fresh download forwarded to native host');
  assert.strictEqual(env.calls.native[0].msg.action, 'add');
  assert.strictEqual(env.calls.native[0].msg.url, 'https://fresh.example/file.bin');
  assert.strictEqual(env.calls.download.length, 0, 'no restore on success');
  assert.strictEqual(env.isEnabled(), true);

  const addCalls = (env) => env.calls.native.filter((x) => x.msg && x.msg.action === 'add');

  // 5. Burst breaker (guard on, the default): 6 fresh downloads pass, the 7th pauses interception
  // and is left to Chrome. Triggering the breaker asks DL8 for its config first.
  const env2 = loadEnv(true);
  for (let i = 0; i < 6; i++) {
    await env2.listeners.onCreated({
      id: 100 + i,
      url: 'https://burst.example/' + i + '.bin',
      state: 'in_progress',
      startTime: new Date().toISOString(),
    });
  }
  assert.strictEqual(addCalls(env2).length, 6, 'first six fresh downloads forwarded');
  assert.strictEqual(env2.isEnabled(), true);
  await env2.listeners.onCreated({
    id: 200,
    url: 'https://burst.example/breaker.bin',
    state: 'in_progress',
    startTime: new Date().toISOString(),
  });
  assert.strictEqual(env2.calls.cancel.length, 6, 'breaker download is not cancelled');
  assert.strictEqual(addCalls(env2).length, 6, 'breaker download is not sent to DL8');
  assert.strictEqual(env2.isEnabled(), false, 'interception pauses itself after a burst');
  assert.ok(env2.calls.native.some((x) => x.msg.action === 'config'), 'burst breaker asks DL8 for config');
  // While paused, even a fresh download is left alone in Chrome.
  await env2.listeners.onCreated({
    id: 201,
    url: 'https://burst.example/after.bin',
    state: 'in_progress',
    startTime: new Date().toISOString(),
  });
  assert.strictEqual(env2.calls.cancel.length, 6, 'paused extension leaves downloads to Chrome');
  assert.strictEqual(addCalls(env2).length, 6);

  // 6. Guard disabled in DL8 options: bursts are allowed (fresh filter still applies).
  const env3 = loadEnv(false);
  for (let i = 0; i < 7; i++) {
    await env3.listeners.onCreated({
      id: 300 + i,
      url: 'https://noguard.example/' + i + '.bin',
      state: 'in_progress',
      startTime: new Date().toISOString(),
    });
  }
  assert.strictEqual(addCalls(env3).length, 7, 'guard off: 7th fresh download is still forwarded');
  assert.strictEqual(env3.calls.cancel.length, 7);
  assert.strictEqual(env3.isEnabled(), true, 'guard off: interception stays enabled');
  // The history-replay filter is not optional: an old item is still ignored with guard off.
  await env3.listeners.onCreated({
    id: 399,
    url: 'https://old.example/history.zip',
    state: 'complete',
    startTime: '2020-01-01T00:00:00.000Z',
  });
  assert.strictEqual(addCalls(env3).length, 7, 'guard off: old history still ignored');
  assert.strictEqual(env3.calls.cancel.length, 7);

  console.log('extension tests passed: startup replay ignored, fresh hand-off works, burst guard on pauses, guard-off option allows bursts');
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
