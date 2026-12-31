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

testBtn.addEventListener('click', () => {
  testBtn.disabled = true;
  launchBtn.style.display = 'none';
  showStatus('', '正在連線到 DL8…');
  chrome.runtime.sendMessage({ type: 'ping-host' }, (res) => {
    testBtn.disabled = false;
    const err = chrome.runtime.lastError;
    if (err) {
      showStatus('err', '無法連線：' + (err.message || err));
      return;
    }
    if (res && res.ok) {
      if (res.running === false) {
        showStatus('err', '原生訊息主機運作正常（DL8 ' + (res.version || '') + '），但 DL8 主程式尚未啟動，所以工作列與系統匣看不到它。');
        launchBtn.style.display = 'block';
      } else {
        showStatus('ok', '已連線到 DL8 ' + (res.version || '') + '（原生訊息主機運作正常，DL8 主程式執行中）');
      }
    } else {
      showStatus('err', '無法連線：' + ((res && res.error) || 'DL8 未註冊原生訊息主機') +
        '。請在 DL8 選項 → 整合按「套用」。');
    }
  });
});

launchBtn.addEventListener('click', () => {
  launchBtn.disabled = true;
  showStatus('', '正在啟動 DL8…');
  chrome.runtime.sendMessage({ type: 'launch-host' }, (res) => {
    launchBtn.disabled = false;
    const err = chrome.runtime.lastError;
    if (err) {
      showStatus('err', '無法啟動：' + (err.message || err));
      return;
    }
    if (res && res.ok) {
      launchBtn.style.display = 'none';
      showStatus('ok', 'DL8 已啟動，請查看工作列或系統匣。');
    } else {
      showStatus('err', '無法啟動 DL8：' + ((res && res.error) || '請直接開啟 dl8.exe'));
    }
  });
});
