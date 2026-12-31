const HOST = 'com.dl8.nmhost';
const enabled = document.getElementById('enabled');
const testBtn = document.getElementById('test');
const launchBtn = document.getElementById('launch');
const statusEl = document.getElementById('status');

chrome.storage.local.get({ enabled: true }, (stored) => {
  enabled.checked = stored.enabled !== false;
});

enabled.addEventListener('change', () => {
  chrome.storage.local.set({ enabled: enabled.checked });
});

function showStatus(kind, text) {
  statusEl.className = kind;
  statusEl.textContent = text;
}

/* Popup talks to the native host directly (the extension's own nativeMessaging permission applies
 * to popup pages too). This keeps the buttons working even if an older background service worker
 * is still cached in a running Chrome. */
function sendToHost(message, callback) {
  try {
    chrome.runtime.sendNativeMessage(HOST, message, (response) => {
      const err = chrome.runtime.lastError;
      if (err) {
        callback({ ok: false, error: err.message || String(err) });
      } else {
        callback(response || { ok: false, error: '原生主機沒有回應' });
      }
    });
  } catch (e) {
    callback({ ok: false, error: String(e) });
  }
}

testBtn.addEventListener('click', () => {
  testBtn.disabled = true;
  showStatus('', '正在連線到 DL8…');
  sendToHost({ action: 'ping' }, (res) => {
    testBtn.disabled = false;
    if (res && res.ok) {
      if (res.running === false) {
        showStatus('err', '原生訊息主機運作正常（DL8 ' + (res.version || '') + '），但 DL8 主程式尚未啟動。');
      } else {
        showStatus('ok', '已連線到 DL8 ' + (res.version || '') + '（原生訊息主機運作正常，DL8 主程式執行中）');
      }
    } else {
      showStatus('err', '無法連線：' + ((res && res.error) || 'DL8 未註冊原生訊息主機'));
    }
  });
});

launchBtn.addEventListener('click', () => {
  launchBtn.disabled = true;
  showStatus('', '正在啟動 DL8…');
  sendToHost({ action: 'launch' }, (res) => {
    launchBtn.disabled = false;
    if (res && res.ok) {
      showStatus('ok', 'DL8 已啟動，請查看工作列或系統匣。');
    } else {
      showStatus('err', '無法啟動 DL8：' + ((res && res.error) || '請直接開啟 dl8.exe'));
    }
  });
});
