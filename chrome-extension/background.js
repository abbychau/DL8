/* DL8 Chrome integration service worker.
 * Intercepts fresh Chrome downloads (http/https/ftp) and hands the URL to DL8 through the
 * native messaging host `com.dl8.nmhost`. Also adds a "download link with DL8" menu.
 *
 * IMPORTANT: On browser startup Chrome can fire `chrome.downloads.onCreated` for every item in
 * the existing download history (a long-standing Chrome quirk). Those items are old and/or not
 * in progress, so we only intercept downloads that are actually fresh and in progress; otherwise
 * DL8 would be flooded with the user's entire download history. A burst breaker pauses
 * interception if too many fresh downloads arrive at once. */

const HOST = 'com.dl8.nmhost';
const RESTORE_GUARD_MS = 15000;
const FRESH_MAX_AGE_MS = 60000; // a real new download is at most a minute old
const FRESH_BOOT_GRACE_MS = 5000; // allow the event that wakes this worker just after start
const BURST_WINDOW_MS = 10000;
const BURST_MAX = 6;

const WORKER_BOOT = Date.now();
const restoring = new Map(); // url -> expiry timestamp
let handoffTimes = [];

function sendToHost(message) {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendNativeMessage(HOST, message, (response) => {
        const err = chrome.runtime.lastError;
        if (err) {
          resolve({ ok: false, error: err.message || String(err) });
        } else {
          resolve(response || { ok: false, error: 'no response from DL8' });
        }
      });
    } catch (e) {
      resolve({ ok: false, error: String(e) });
    }
  });
}

async function isEnabled() {
  const stored = await chrome.storage.local.get({ enabled: true });
  return stored.enabled !== false;
}

function badge(ok) {
  try {
    if (ok) {
      chrome.action.setBadgeText({ text: '' });
    } else {
      chrome.action.setBadgeBackgroundColor({ color: '#d64541' });
      chrome.action.setBadgeText({ text: '!' });
    }
  } catch (e) {}
}

function supportedUrl(raw) {
  if (!raw) return false;
  try {
    const u = new URL(raw);
    return u.protocol === 'http:' || u.protocol === 'https:' || u.protocol === 'ftp:';
  } catch (e) {
    return false;
  }
}

/* Chrome's startup replay passes old DownloadItems (complete/interrupted, old startTime). Only a
 * brand-new, in-progress download that started after this worker booted (with a small grace for
 * the event that woke the worker) is a genuine download to intercept. */
function isFreshRealDownload(item, nowMs) {
  if (!item) return false;
  if (item.state !== 'in_progress') return false;
  const started = Date.parse(item.startTime || '');
  if (!Number.isFinite(started)) return false;
  const now = typeof nowMs === 'number' ? nowMs : Date.now();
  if (now - started > FRESH_MAX_AGE_MS) return false;
  if (started < WORKER_BOOT - FRESH_BOOT_GRACE_MS) return false;
  return true;
}

function pruneHandoffs(now) {
  handoffTimes = handoffTimes.filter((t) => now - t < BURST_WINDOW_MS);
}

/* Burst query:
 *  - returns true  -> proceed (and record this hand-off)
 *  - returns false -> guard tripped; caller pauses interception
 * The DL8 option "ChromeBurstGuard" (default on) can be turned off by the user; when it is off,
 * bursts are allowed and only the history-replay filter remains active. */
async function handoffAllowed(nowMs) {
  const now = typeof nowMs === 'number' ? nowMs : Date.now();
  pruneHandoffs(now);
  if (handoffTimes.length < BURST_MAX) {
    handoffTimes.push(now);
    return true;
  }
  const cfg = await sendToHost({ action: 'config' });
  const guardEnabled = !(cfg && cfg.ok && cfg.chrome_burst_guard === false);
  if (!guardEnabled) {
    handoffTimes.push(now);
    return true;
  }
  return false;
}

function isGuarded(url) {
  const until = restoring.get(url);
  if (!until) return false;
  if (Date.now() > until) {
    restoring.delete(url);
    return false;
  }
  return true;
}

async function restoreDownload(url, filename) {
  restoring.set(url, Date.now() + RESTORE_GUARD_MS);
  try {
    await chrome.downloads.download({ url, filename, saveAs: false });
  } catch (e) {
    restoring.delete(url);
  }
}

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: 'dl8-link',
      title: '使用 DL8 下載連結',
      contexts: ['link'],
    });
    chrome.contextMenus.create({
      id: 'dl8-media',
      title: '使用 DL8 下載媒體',
      contexts: ['video', 'audio'],
    });
  });
});

chrome.contextMenus.onClicked.addListener(async (info) => {
  if (info.menuItemId !== 'dl8-link' && info.menuItemId !== 'dl8-media') return;
  const url = info.linkUrl || info.srcUrl;
  if (!supportedUrl(url)) return;
  const res = await sendToHost({ action: 'add', url, referrer: info.pageUrl || '' });
  badge(!!res.ok);
});

chrome.downloads.onCreated.addListener(async (item) => {
  if (!item || !item.id || !item.url) return;
  if (item.byExtensionId) return;
  if (!supportedUrl(item.url)) return; // blob:, data:, chrome-extension: stay in Chrome
  // Ignore Chrome's startup replay of the existing download history (not real new downloads).
  if (!isFreshRealDownload(item)) return;
  if (!(await isEnabled())) return;
  if (isGuarded(item.url)) return;

  // Safety valve: if too many downloads arrive in a burst and DL8's burst guard is enabled,
  // stop intercepting and leave them to Chrome, then switch interception off so the user can
  // review what is happening. Users can disable the guard in DL8 -> Options -> Integration.
  if (!(await handoffAllowed(Date.now()))) {
    try {
      await chrome.storage.local.set({ enabled: false });
    } catch (e) {}
    badge(false);
    return;
  }

  // Cancel Chrome's copy first, then hand it to DL8. If DL8 is unavailable, restore the
  // download in Chrome so the user never loses it.
  try {
    await chrome.downloads.cancel(item.id);
    await chrome.downloads.erase({ id: item.id });
  } catch (e) {}

  const res = await sendToHost({ action: 'add', url: item.url, filename: item.filename || '' });
  if (res && res.ok) {
    badge(true);
  } else {
    badge(false);
    await restoreDownload(item.url, undefined);
  }
});

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (msg && msg.type === 'ping-host') {
    sendToHost({ action: 'ping' }).then(sendResponse);
    return true;
  }
  if (msg && msg.type === 'launch-host') {
    sendToHost({ action: 'launch' }).then(sendResponse);
    return true;
  }
  return false;
});
