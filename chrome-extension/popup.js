const enabled = document.getElementById('enabled');
const testBtn = document.getElementById('test');
const statusEl = document.getElementById('status');

chrome.storage.local.get({ enabled: true }, (stored) => {
  enabled.checked = stored.enabled !== false;
});

enabled.addEventListener('change', () => {
  chrome.storage.local.set({ enabled: enabled.checked });
});

testBtn.addEventListener('click', () => {
  testBtn.disabled = true;
  statusEl.className = '';
  statusEl.textContent = '正在連線到 DL8…';
  chrome.runtime.sendMessage({ type: 'ping-host' }, (res) => {
    testBtn.disabled = false;
    const err = chrome.runtime.lastError;
    if (err) {
      statusEl.className = 'err';
      statusEl.textContent = '無法連線：' + (err.message || err);
      return;
    }
    if (res && res.ok) {
      statusEl.className = 'ok';
      statusEl.textContent = '已連線到 DL8 ' + (res.version || '') + '（原生訊息主機運作正常）';
    } else {
      statusEl.className = 'err';
      statusEl.textContent = '無法連線：' + ((res && res.error) || 'DL8 未註冊原生訊息主機') +
        '。請在 DL8 選項 → 整合按「套用」。';
    }
  });
});
