/**
 * LombokDownload MV3 service worker.
 *
 * NOTE: at packaging time the contents of extensions/shared/ are copied into
 * a shared/ folder next to this file (importScripts resolves relative to the
 * worker location). See packaging/release workflow (Stage 6).
 */
importScripts('shared/nmh-client.js', 'shared/exclusion.js');

const api = chrome;

async function userExclusions() {
  const stored = await api.storage.local.get({ excludedExtensions: [], excludedDomains: [] });
  return { extensions: stored.excludedExtensions, domains: stored.excludedDomains };
}

async function interceptDownloadItem(item) {
  const url = item.finalUrl || item.url || '';
  const exclusions = await userExclusions();
  if (!LdIntercept.shouldIntercept(url, exclusions)) return;
  if (item.state && item.state.current !== 'in_progress') return;
  try {
    await api.downloads.cancel(item.id);
  } catch (e) {
    // The download may already have completed; nothing to hand over then.
    return;
  }
  try {
    const result = await LdNmhClient.call('enqueue_single', {
      url,
      filename: item.filename ? String(item.filename).split(/[\\/]/).pop() : undefined,
    });
    console.info('LombokDownload: handed off', url, result);
  } catch (e) {
    console.warn('LombokDownload: native host not reachable:', e && e.message);
  }
}

api.downloads.onCreated.addListener((item) => {
  interceptDownloadItem(item);
});

// Popup -> worker bridge for batch enqueueing (keeps one native port alive).
api.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (msg && msg.type === 'enqueue_batch' && Array.isArray(msg.urls)) {
    LdNmhClient.call('enqueue_batch', { urls: msg.urls })
      .then((result) => sendResponse({ ok: true, result }))
      .catch((e) => sendResponse({ ok: false, error: String(e && e.message) }));
    return true; // async response
  }
  return false;
});
