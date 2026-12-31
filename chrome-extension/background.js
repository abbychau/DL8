/* DL8 Chrome integration service worker.
 * Intercepts Chrome downloads (http/https/ftp) and hands the URL to DL8 through the
 * native messaging host `com.dl8.nmhost`. Also adds a "download link with DL8" menu. */

const HOST = 'com.dl8.nmhost';
const RESTORE_GUARD_MS = 15000;
const restoring = new Map(); // url -> expiry timestamp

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
  if (!(await isEnabled())) return;
  if (isGuarded(item.url)) return;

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
  return false;
});
