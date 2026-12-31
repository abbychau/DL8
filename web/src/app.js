/* DL8 landing page interactions: theme toggle, screenshot lightbox, copy SHA-256. */
(function () {
  'use strict';

  var root = document.documentElement;
  var THEME_KEY = 'dl8-theme';
  var toggle = document.getElementById('theme-toggle');
  var media = window.matchMedia('(prefers-color-scheme: dark)');

  function applyTheme(theme) {
    root.setAttribute('data-theme', theme);
    if (toggle) toggle.checked = theme === 'dark';
  }

  applyTheme(root.getAttribute('data-theme') === 'dark' ? 'dark' : 'light');

  if (toggle) {
    toggle.addEventListener('change', function () {
      var next = toggle.checked ? 'dark' : 'light';
      applyTheme(next);
      try {
        localStorage.setItem(THEME_KEY, next);
      } catch (e) {}
    });
  }

  if (media && typeof media.addEventListener === 'function') {
    media.addEventListener('change', function (ev) {
      var stored = null;
      try {
        stored = localStorage.getItem(THEME_KEY);
      } catch (e) {}
      if (!stored) applyTheme(ev.matches ? 'dark' : 'light');
    });
  }

  // Close the mobile dropdown after choosing a link.
  document.querySelectorAll('.dropdown a[href^="#"]').forEach(function (link) {
    link.addEventListener('click', function () {
      if (document.activeElement && typeof document.activeElement.blur === 'function') {
        document.activeElement.blur();
      }
    });
  });

  // Screenshot lightbox.
  var shots = Array.prototype.slice.call(document.querySelectorAll('.shot'));
  var modal = document.getElementById('shot-modal');
  var modalImg = document.getElementById('shot-modal-img');
  var modalTitle = document.getElementById('shot-modal-title');
  var modalCaption = document.getElementById('shot-modal-caption');

  shots.forEach(function (shot) {
    shot.addEventListener('click', function () {
      if (!modal || typeof modal.showModal !== 'function') return;
      modalImg.src = shot.getAttribute('data-src');
      modalImg.alt = shot.getAttribute('data-title') || '';
      modalTitle.textContent = shot.getAttribute('data-title') || '';
      modalCaption.textContent = shot.getAttribute('data-caption') || '';
      modal.showModal();
    });
  });

  if (modal) {
    modal.addEventListener('click', function (ev) {
      if (ev.target === modal) modal.close();
    });
  }

  // Copy SHA-256.
  var copyBtn = document.getElementById('copy-sha');
  var copyLabel = document.getElementById('copy-sha-label');

  function fallbackCopy(text) {
    var ta = document.createElement('textarea');
    ta.value = text;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    var ok = false;
    try {
      ok = document.execCommand('copy');
    } catch (e) {}
    document.body.removeChild(ta);
    return ok;
  }

  if (copyBtn && copyLabel) {
    copyBtn.addEventListener('click', function () {
      var sha = copyBtn.getAttribute('data-sha') || '';
      function done(ok) {
        copyLabel.textContent = ok ? '已複製 ✓' : '請手動選取';
        window.setTimeout(function () {
          copyLabel.textContent = '複製';
        }, 1800);
      }
      if (navigator.clipboard && window.isSecureContext) {
        navigator.clipboard.writeText(sha).then(
          function () {
            done(true);
          },
          function () {
            done(fallbackCopy(sha));
          }
        );
      } else {
        done(fallbackCopy(sha));
      }
    });
  }
})();
