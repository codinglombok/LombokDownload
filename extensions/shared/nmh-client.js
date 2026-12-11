/**
 * Cross-browser Native Messaging client for lombokdownload-nmh.
 *
 * Loaded by both the Chromium (MV3 service worker via importScripts) and
 * the Firefox (MV2 background page via importScripts) extension. The host
 * must be registered first:
 *   lombokdownload-nmh install --chrome-id <ID> --firefox-id <ID>
 */
(function (global) {
  'use strict';

  const HOST_NAME = 'codinglombok.lombokdownload';
  const api = global.browser || global.chrome;

  let port = null;
  let nextRequestId = 1;
  const pending = new Map();
  const pushListeners = [];

  function ensurePort() {
    if (port) return port;
    port = api.runtime.connectNative(HOST_NAME);
    port.onMessage.addListener((msg) => {
      if (msg && typeof msg.requestId === 'number' && pending.has(msg.requestId)) {
        const { resolve, reject } = pending.get(msg.requestId);
        pending.delete(msg.requestId);
        if (msg.error) {
          reject(new Error(msg.error.message || JSON.stringify(msg.error)));
        } else {
          resolve(msg.result);
        }
        return;
      }
      // Unsolicited push (status updates) for future use.
      pushListeners.forEach((fn) => {
        try {
          fn(msg);
        } catch (e) {
          /* listener errors must not break the port */
        }
      });
    });
    port.onDisconnect.addListener(() => {
      const err = api.runtime.lastError;
      const wasPort = port;
      port = null;
      pending.forEach(({ reject }) =>
        reject(new Error('native host disconnected' + (err ? ': ' + err.message : '')))
      );
      pending.clear();
      if (wasPort) pushListeners.forEach((fn) => fn({ type: 'disconnect' }));
    });
    return port;
  }

  /**
   * Sends a JSON-RPC style request to the host.
   * @param {string} method one of ping|enqueue_single|enqueue_batch|
   *                        get_status|pause_task|resume_task|update_concurrency
   * @param {object} params method parameters
   * @returns {Promise<object>} the host's result
   */
  function call(method, params = {}) {
    const p = ensurePort();
    const requestId = nextRequestId++;
    return new Promise((resolve, reject) => {
      pending.set(requestId, { resolve, reject });
      try {
        p.postMessage({ requestId, method, params });
      } catch (e) {
        pending.delete(requestId);
        reject(e);
      }
    });
  }

  /** True when the native host port is currently connected. */
  function isConnected() {
    return port !== null;
  }

  /** Registers a listener for unsolicited host messages. */
  function onPush(fn) {
    pushListeners.push(fn);
  }

  global.LdNmhClient = { call, isConnected, onPush, HOST_NAME };
})(typeof globalThis !== 'undefined' ? globalThis : self);
