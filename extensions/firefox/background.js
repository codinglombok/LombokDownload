/**
 * LombokDownload Firefox background page (MV2, non-persistent).
 * Shared code (shared/nmh-client.js, shared/exclusion.js) is copied next to
 * this file at packaging time.
 */
importScripts('shared/nmh-client.js', 'shared/exclusion.js');

const api = browser;

async function userExclusions() {
  const stored = await api.storage.local.get({ excludedExtensions: [], excludedDomains: [] });
  return { extensions: stored.excludedExtensions, domains: stored.excludedDomains };
}

async function interceptDownloadItem(item) {
  const url = item.url || '';
  const exclusions = await userExclusions();
  if (!LdIntercept.shouldIntercept(url, exclusions)) return;
  if (item.state && item.state.current !== 'in_progress') return;
  try {
    await api.downloads.cancel(item.id);
  } catch (e) {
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

api.runtime.onMessage.addListener((msg, _sender) => {
  if (msg && msg.type === 'enqueue_batch' && Array.isArray(msg.urls)) {
    return LdNmhClient.call('enqueue_batch', { urls: msg.urls })
      .then((result) => ({ ok: true, result }))
      .catch((e) => ({ ok: false, error: String(e && e.message) }));
  }
  return false;
});
