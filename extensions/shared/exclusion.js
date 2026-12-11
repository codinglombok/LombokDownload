/**
 * Download interception policy shared by the Chromium and Firefox
 * extensions: decides which browser downloads should be handed over to the
 * LombokDownload engine and which are left to the browser.
 */
(function (global) {
  'use strict';

  // File types that make no sense to re-download (pages, streams, ads).
  const DEFAULT_EXCLUDED_EXTENSIONS = [
    '.html', '.htm', '.xhtml', '.php', '.aspx', '.jsp', '.cgi', '.svg',
    '.css', '.js', '.json', '.png', '.jpg', '.jpeg', '.gif', '.webp', '.ico',
  ];

  // Domains whose traffic must never be intercepted (streaming, ads, CDNs).
  const DEFAULT_EXCLUDED_DOMAINS = [
    'youtube.com', 'googlevideo.com', 'twitch.tv', 'netflix.com',
    'doubleclick.net', 'googlesyndication.com', 'google-analytics.com',
  ];

  function urlWithoutQuery(url) {
    const i = url.indexOf('?');
    return i === -1 ? url : url.slice(0, i);
  }

  function extensionOf(url) {
    const clean = urlWithoutQuery(url);
    const last = clean.split('/').pop() || '';
    const dot = last.lastIndexOf('.');
    if (dot === -1 || dot === last.length - 1) return '';
    return last.slice(dot).toLowerCase();
  }

  function hostOf(url) {
    try {
      return new URL(url).hostname.toLowerCase();
    } catch (e) {
      return '';
    }
  }

  function matchesDomain(host, domain) {
    if (!host || !domain) return false;
    const d = domain.toLowerCase().replace(/^www\./, '');
    return host === d || host.endsWith('.' + d);
  }

  /**
   * @param {string} url download URL
   * @param {{extensions?: string[], domains?: string[]}} userExclusions
   * @returns {boolean} true when the download should be intercepted
   */
  function shouldIntercept(url, userExclusions = {}) {
    if (!url || !/^https?:/i.test(url)) return false;
    const excludedExtensions = [...DEFAULT_EXCLUDED_EXTENSIONS,
      ...(userExclusions.extensions || [])];
    const excludedDomains = [...DEFAULT_EXCLUDED_DOMAINS,
      ...(userExclusions.domains || [])];
    const host = hostOf(url);
    if (excludedDomains.some((d) => matchesDomain(host, d))) return false;
    if (excludedExtensions.includes(extensionOf(url))) return false;
    return true;
  }

  global.LdIntercept = {
    shouldIntercept,
    extensionOf,
    hostOf,
    DEFAULT_EXCLUDED_EXTENSIONS,
    DEFAULT_EXCLUDED_DOMAINS,
  };
})(typeof globalThis !== 'undefined' ? globalThis : self);
