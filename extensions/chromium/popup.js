/**
 * LombokDownload popup logic. No inline scripts (MV3 CSP): all behaviour
 * lives here and every message goes through the native messaging client.
 */
(function () {
  'use strict';

  const api = window.browser || window.chrome;
  const $ = (id) => document.getElementById(id);
  const i18n = (key) => (api.i18n && api.i18n.getMessage(key)) || '';

  // Localize static labels (12 languages via _locales, Stage 4 files).
  document.querySelectorAll('[data-i18n]').forEach((el) => {
    const msg = i18n(el.getAttribute('data-i18n'));
    if (msg) el.textContent = msg;
  });
  $('host-status').title = i18n('hostStatusTitle');

  function setDot(on) {
    const dot = $('host-status');
    dot.classList.remove('on', 'off');
    dot.classList.add(on ? 'on' : 'off');
  }

  LdNmhClient.onPush(() => refreshStatus());

  async function ping() {
    try {
      await LdNmhClient.call('ping');
      setDot(true);
    } catch (e) {
      setDot(false);
    }
  }

  async function loadSettings() {
    const stored = await api.storage.local.get({ maxConcurrentFiles: 3 });
    $('concurrency').value = stored.maxConcurrentFiles;
  }

  async function saveSettings() {
    const max = Math.min(16, Math.max(1, parseInt($('concurrency').value, 10) || 3));
    $('concurrency').value = max;
    await api.storage.local.set({ maxConcurrentFiles: max });
    const res = await LdNmhClient.call('update_concurrency', { max });
    $('saved-msg').classList.remove('hidden');
    setTimeout(() => $('saved-msg').classList.add('hidden'), 1500);
    return res;
  }

  async function grabLinks() {
    const filterInput = $('grab-filter').value.trim();
    const looksRegex = /[(\\[\^|]/.test(filterInput);
    const filter = looksRegex
      ? { regex: filterInput }
      : { extensions: filterInput.split(/[\s,]+/).filter(Boolean) };
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    $('grab-result').textContent = i18n('grabbingMsg') || '…';
    const injection = await api.scripting.executeScript({
      target: { tabId: tab.id },
      func: LdCollectLinks,
      args: [filter],
    });
    const urls = (injection && injection[0] && injection[0].result) || [];
    if (urls.length === 0) {
      $('grab-result').textContent = i18n('grabFound').replace('$count$', '0');
      return;
    }
    $('grab-result').textContent = i18n('grabFound').replace('$count$', String(urls.length));
    const response = await api.runtime.sendMessage({ type: 'enqueue_batch', urls });
    if (response && response.ok) {
      $('grab-result').textContent = (i18n('grabSent') || 'sent').replace('$count$', String(urls.length));
      refreshStatus();
    } else {
      $('grab-result').textContent = (response && response.error) || 'error';
    }
  }

  function taskRow(task) {
    const li = document.createElement('li');
    const state = document.createElement('span');
    state.className = 'state ' + task.status;
    state.textContent = i18n('taskState' + task.status.charAt(0).toUpperCase() + task.status.slice(1)) || task.status;
    const info = document.createElement('span');
    const total = task.total_bytes != null ? task.total_bytes : '?';
    info.textContent = `#${task.id} ${task.url} — ${task.bytes_done}/${total}`;
    li.appendChild(state);
    li.appendChild(info);
    const btn = document.createElement('button');
    btn.className = 'mini';
    btn.textContent = task.status === 'paused' ? i18n('resumeButton') : i18n('pauseButton');
    btn.addEventListener('click', () => {
      const method = task.status === 'paused' ? 'resume_task' : 'pause_task';
      LdNmhClient.call(method, { id: task.id }).then(refreshStatus);
    });
    li.appendChild(btn);
    return li;
  }

  async function refreshStatus() {
    let tasks = [];
    try {
      const res = await LdNmhClient.call('get_status');
      tasks = (res && res.tasks) || [];
      setDot(true);
    } catch (e) {
      setDot(false);
    }
    const list = $('task-list');
    list.textContent = '';
    tasks.forEach((t) => list.appendChild(taskRow(t)));
    $('empty-status').classList.toggle('hidden', tasks.length > 0);
  }

  $('save-settings').addEventListener('click', () => saveSettings().then(refreshStatus));
  $('grab-links').addEventListener('click', () => grabLinks());

  loadSettings().then(() => ping()).then(refreshStatus);
  setInterval(refreshStatus, 1500);
})();
