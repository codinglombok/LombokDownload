/**
 * Batch link grabber. This function is serialized and injected into the
 * active tab via `chrome.scripting.executeScript` / `browser.scripting`
 * (or `browser.tabs.executeScript` with a code string), so it must stay
 * fully self-contained: no imports, no external references.
 *
 * @param {{regex?: string, extensions?: string[]}} filter
 * @returns {string[]} absolute, de-duplicated links matching the filter
 */
function collectLinks(filter) {
  const opts = filter || {};
  let re = null;
  if (opts.regex) {
    try {
      re = new RegExp(opts.regex, 'i');
    } catch (e) {
      re = null;
    }
  }
  const extensions = (opts.extensions || []).map((x) => String(x).toLowerCase());

  const hrefs = [];
  document.querySelectorAll('a[href]').forEach((a) => {
    hrefs.push(a.href);
  });

  const seen = new Set();
  const results = [];
  for (const href of hrefs) {
    if (!href || !/^https?:/i.test(href)) continue;
    if (seen.has(href)) continue;
    let match = re ? re.test(href) : extensions.length === 0;
    if (!match && extensions.length > 0) {
      const path = href.split('?')[0].toLowerCase();
      match = extensions.some((ext) => path.endsWith(ext));
    }
    if (match) {
      seen.add(href);
      results.push(href);
    }
  }
  return results;
}

// Export for popup usage (script tag) while staying injectable as a plain
// function reference.
if (typeof globalThis !== 'undefined') {
  globalThis.LdCollectLinks = collectLinks;
}
