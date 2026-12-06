import { existsSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createNativeDeclarationCache, declaredNativeNames } from './native-cache.mjs';
import { startNativeIntegration } from './native-host.mjs';
import { scheduleRelaunchWithDebugPort } from './launcher.mjs';
import { parseSessionData } from './session-parser.mjs';
import { migrateLegacyPowertoolsData, pluginDataDir } from './paths.mjs';
import { GOAL_RENDERER_SCRIPT, handleGoalRpc } from './goal-toggle.mjs';

const LIB_DIR = dirname(fileURLToPath(import.meta.url));
const REPO_DIR = dirname(LIB_DIR);

const DEFAULT_PROJECT_OVERRIDE = Object.freeze({
  name: 'hmstoolantigravity-vi',
  brandName: 'hmstoolantigravity-vi',
  githubUrl: 'https://github.com/hoangminhsang989/antigravity-vi',
  subscriptionUrl: ''
});

const SOURCE_PRELUDE = [
  'globalThis.__agyPowertoolsHost = function (raw) {',
  '  let reqId = 0;',
  '  try { reqId = JSON.parse(raw)?.id || 0; } catch {}',
  '  const bridge = globalThis.__agyPtBridge;',
  '  if (!bridge || typeof bridge.rpc !== "function") {',
  '    globalThis.__agyPowertoolsReceive?.(reqId, { error: "IPC bridge unavailable" });',
  '    return;',
  '  }',
  '  Promise.resolve(bridge.rpc(raw)).then(',
  '    (res) => {',
  '      const id = res && typeof res === "object" && res.id ? res.id : reqId;',
  '      const reply = res && typeof res === "object" && "reply" in res ? res.reply : { error: "Empty IPC reply" };',
  '      if (id) globalThis.__agyPowertoolsReceive?.(id, reply);',
  '    },',
  '    (err) => {',
  '      if (reqId) globalThis.__agyPowertoolsReceive?.(reqId, { error: err?.message || "IPC error" });',
  '    }',
  '  );',
  '};'
].join('\n');

export function loadViExtras(repoDir = REPO_DIR) {
  try {
    const file = join(repoDir, 'vi-extras.json');
    if (!existsSync(file)) return [];
    const parsed = JSON.parse(readFileSync(file, 'utf8'));
    const list = Array.isArray(parsed?.vi) ? parsed.vi : [];
    return list.filter(
      pair => Array.isArray(pair) && pair.length >= 2 && typeof pair[0] === 'string' && typeof pair[1] === 'string'
    );
  } catch {
    return [];
  }
}

export function buildElectronHostAdapter({
  electron,
  getHubWindows,
  dataDir = pluginDataDir(),
  fallbackMainFetch
} = {}) {
  const bindingReceivers = new Map();
  const pendingReplies = new Map();
  const hookedContents = new WeakSet();
  let syncHandler = () => {};

  const scheduleSync = (() => {
    let timer = null;
    return (delayMs = 50) => {
      if (timer) return;
      timer = setTimeout(() => {
        timer = null;
        try { syncHandler(); } catch {}
      }, delayMs);
    };
  })();

  const rejectPendingForWc = (wcId, reason = 'Renderer destroyed') => {
    const prefix = `${wcId}:`;
    for (const [key, entry] of pendingReplies) {
      if (!key.startsWith(prefix)) continue;
      clearTimeout(entry.timer);
      pendingReplies.delete(key);
      entry.resolve({ id: entry.id, reply: { error: reason } });
    }
  };

  const resolveEndpoint = (endpoint) => {
    if (typeof endpoint !== 'string') return null;
    const wcMatch = endpoint.match(/^electron:\/\/wc\/(\d+)$/);
    if (wcMatch) {
      const wcId = Number(wcMatch[1]);
      const wc = electron?.webContents?.fromId?.(wcId);
      if (!wc || wc.isDestroyed?.()) return null;
      return { kind: 'wc', wcId, wc, execTarget: wc, frameId: `main-${wcId}` };
    }
    const frameMatch = endpoint.match(/^electron:\/\/frame\/(\d+)\/(\d+)\/(\d+)$/);
    if (frameMatch) {
      const wcId = Number(frameMatch[1]);
      const procId = Number(frameMatch[2]);
      const routingId = Number(frameMatch[3]);
      const wc = electron?.webContents?.fromId?.(wcId);
      const frame = electron?.webFrameMain?.fromId?.(procId, routingId);
      if (!wc || wc.isDestroyed?.() || !frame || frame.isDestroyed?.()) return null;
      return { kind: 'frame', wcId, wc, frame, execTarget: frame, frameId: `frame-${wcId}-${procId}-${routingId}` };
    }
    return null;
  };

  const lastGoalInjectByWc = new WeakMap();
  const hookWebContents = (wc) => {
    if (!wc || wc.isDestroyed?.() || hookedContents.has(wc)) return;
    hookedContents.add(wc);
    const injectGoalToggle = () => {
      try {
        const u = wc.getURL?.() || '';
        if (!/^https?:\/\/(?:127\.0\.0\.1|localhost|\[::1\]):/i.test(u)) return;
        const now = Date.now();
        if (now - (lastGoalInjectByWc.get(wc) || 0) < 1500) return;
        lastGoalInjectByWc.set(wc, now);
        wc.executeJavaScript?.(GOAL_RENDERER_SCRIPT, false)?.catch?.(() => {});
      } catch {}
    };
    const trigger = () => {
      scheduleSync(40);
    };
    const onNavOrLoad = () => {
      injectGoalToggle();
      scheduleSync(40);
    };
    wc.on?.('did-finish-load', onNavOrLoad);
    wc.on?.('dom-ready', onNavOrLoad);
    wc.on?.('did-navigate', onNavOrLoad);
    wc.on?.('did-frame-finish-load', trigger);
    wc.on?.('page-title-updated', trigger);
    injectGoalToggle();
    wc.once?.('destroyed', () => {
      bindingReceivers.delete(wc.id);
      rejectPendingForWc(wc.id);
    });
  };

  const registerHandlers = () => {
    const ipcMain = electron?.ipcMain;
    if (!ipcMain) return;
    ipcMain.removeHandler?.('agy-pt:rpc');
    ipcMain.handle('agy-pt:rpc', async (event, rawPayload) => {
      const wc = event?.sender;
      const wcId = wc?.id;
      let reqId = 0;
      let parsedPayload = null;
      try {
        parsedPayload = typeof rawPayload === 'string' ? JSON.parse(rawPayload) : rawPayload;
        reqId = parsedPayload?.id || 0;
      } catch {}
      if (!wcId || !reqId) return { id: reqId, reply: { error: 'Invalid RPC request' } };
      const goalReply = handleGoalRpc(parsedPayload);
      if (goalReply !== null) {
        return { id: reqId, reply: goalReply };
      }
      let receiver = bindingReceivers.get(wcId);
      if (!receiver) {
        await Promise.resolve().then(() => syncHandler());
        receiver = bindingReceivers.get(wcId);
      }
      if (typeof receiver !== 'function') {
        return { id: reqId, reply: { error: 'Powertools host is not attached to this window yet' } };
      }
      return await new Promise((resolve) => {
        const key = `${wcId}:${reqId}`;
        const timer = setTimeout(() => {
          pendingReplies.delete(key);
          resolve({ id: reqId, reply: { error: 'Powertools IPC timeout' } });
        }, 25000);
        pendingReplies.set(key, { id: reqId, resolve, timer });
        try {
          receiver({
            method: 'Runtime.bindingCalled',
            params: {
              name: '__agyPowertoolsHost',
              executionContextId: 1,
              payload: typeof rawPayload === 'string' ? rawPayload : JSON.stringify(rawPayload)
            }
          });
        } catch (err) {
          clearTimeout(timer);
          pendingReplies.delete(key);
          resolve({ id: reqId, reply: { error: err?.message || 'RPC dispatch failed' } });
        }
      });
    });
    ipcMain.on('agy-pt:frame-ready', (event) => {
      if (event?.sender) hookWebContents(event.sender);
      scheduleSync(30);
    });
    electron?.app?.on?.('web-contents-created', (_ev, wc) => hookWebContents(wc));
  };

  // Theo doi script can chay lai moi lan reload (Page.addScriptToEvaluateOnNewDocument) va tranh gan trung hook tren cung wc.
  const newDocScriptsByWc = new WeakMap();
  const hookedDocWcs = new WeakSet();
  const docRunFlagByWc = new WeakMap();

  const ensureDocScriptHook = (wc) => {
    if (!wc || hookedDocWcs.has(wc) || typeof wc.on !== 'function') return;
    hookedDocWcs.add(wc);
    const runDocScripts = async (fromDomReady) => {
      if (wc.isDestroyed?.()) return;
      if (fromDomReady) {
        docRunFlagByWc.set(wc, true);
      } else if (docRunFlagByWc.get(wc)) {
        docRunFlagByWc.set(wc, false);
        return;
      }
      const scripts = newDocScriptsByWc.get(wc);
      if (!scripts || !scripts.size) return;
      for (const entry of scripts.values()) {
        if (wc.isDestroyed?.()) break;
        const execTarget = entry?.execTarget || wc;
        if (typeof execTarget?.executeJavaScript !== 'function') continue;
        try {
          await execTarget.executeJavaScript(String(entry.source || ''), false);
        } catch {}
      }
    };
    const onStartLoading = () => docRunFlagByWc.set(wc, false);
    const onDomReady = () => { void runDocScripts(true); };
    const onDidFinishLoad = () => { void runDocScripts(false); };
    const cleanupDocHooks = () => {
      wc.off?.('did-start-loading', onStartLoading) ?? wc.removeListener?.('did-start-loading', onStartLoading);
      wc.off?.('dom-ready', onDomReady) ?? wc.removeListener?.('dom-ready', onDomReady);
      wc.off?.('did-finish-load', onDidFinishLoad) ?? wc.removeListener?.('did-finish-load', onDidFinishLoad);
      wc.off?.('destroyed', cleanupDocHooks) ?? wc.removeListener?.('destroyed', cleanupDocHooks);
      newDocScriptsByWc.delete(wc);
      docRunFlagByWc.delete(wc);
    };
    wc.on('did-start-loading', onStartLoading);
    wc.on('dom-ready', onDomReady);
    wc.on('did-finish-load', onDidFinishLoad);
    wc.once?.('destroyed', cleanupDocHooks);
  };

  const listTargets = () => {
    const wins = new Set([
      ...(typeof getHubWindows === 'function' ? (getHubWindows() || []) : []),
      ...(electron?.BrowserWindow?.getAllWindows?.() || [])
    ]);
    const targets = [];
    const seenWcIds = new Set();
    for (const win of wins) {
      if (!win || win.isDestroyed?.()) continue;
      const wc = win.webContents;
      if (!wc || wc.isDestroyed?.() || seenWcIds.has(wc.id)) continue;
      seenWcIds.add(wc.id);
      hookWebContents(wc);
      let url = '';
      try { url = wc.getURL?.() || ''; } catch {}
      if (!url) continue;
      let parsed;
      try { parsed = new URL(url); } catch { continue; }
      if (parsed.protocol === 'https:' && ['127.0.0.1', 'localhost', '[::1]'].includes(parsed.hostname)) {
        let rawTitle = '';
        try { rawTitle = wc.getTitle?.() || ''; } catch {}
        const hasHubSuffix = /(?:(?:^| - |\(\d+\) )Antigravity(?:\s*(?:\([^)]+\)|\[[^\]]+\]))?|(?:\s|^)(?:\((?:SSH|WSL):\s*[^)]+\)|\[(?:SSH|WSL):\s*[^\]]+\]))$/.test(rawTitle);
        const title = hasHubSuffix ? rawTitle : (rawTitle ? `${rawTitle} - Antigravity` : 'Antigravity');
        targets.push({
          id: `wc-${wc.id}`,
          type: 'page',
          title,
          url,
          webSocketDebuggerUrl: `electron://wc/${wc.id}`
        });
      }
      const frames = wc.mainFrame?.framesInSubtree || [];
      for (const frame of frames) {
        if (!frame || frame === wc.mainFrame || frame.isDestroyed?.()) continue;
        const fUrl = frame.url || '';
        if (!/^plugin:\/\/swarm--swarm_board-/i.test(fUrl)) continue;
        const fid = `frame-${wc.id}-${frame.processId}-${frame.routingId}`;
        targets.push({
          id: fid,
          type: 'iframe',
          title: 'Swarm',
          url: fUrl,
          webSocketDebuggerUrl: `electron://frame/${wc.id}/${frame.processId}/${frame.routingId}`
        });
      }
    }
    return targets;
  };

  const connect = async (endpoint) => {
    const resolved = resolveEndpoint(endpoint);
    if (!resolved) throw new Error(`Target unavailable: ${endpoint}`);
    const { kind, wcId, wc, execTarget, frameId } = resolved;
    const listeners = new Set();
    const closeListeners = new Set();
    const sessionDocScriptIds = new Set();
    let closed = false;

    const emitEvent = (event) => {
      for (const cb of listeners) {
        try { cb(event); } catch {}
      }
    };
    const markClosed = () => {
      if (closed) return;
      closed = true;
      wc.off?.('destroyed', markClosed) ?? wc.removeListener?.('destroyed', markClosed);
      const scripts = newDocScriptsByWc.get(wc);
      if (scripts) {
        for (const id of sessionDocScriptIds) scripts.delete(id);
      }
      sessionDocScriptIds.clear();
      if (kind === 'wc' && bindingReceivers.get(wcId) === emitEvent) {
        bindingReceivers.delete(wcId);
      }
      for (const cb of closeListeners) {
        try { cb(); } catch {}
      }
    };
    wc.once?.('destroyed', markClosed);

    const client = {
      endpoint,
      frameId,
      wcId,
      socket: {
        addEventListener(type, fn) {
          if (type === 'close' && typeof fn === 'function') closeListeners.add(fn);
        },
        close() {
          markClosed();
        }
      },
      onEvent(fn) {
        if (typeof fn === 'function') listeners.add(fn);
      },
      async deliverReply(id, reply) {
        const key = `${wcId}:${id}`;
        const pending = pendingReplies.get(key);
        if (pending) {
          clearTimeout(pending.timer);
          pendingReplies.delete(key);
          pending.resolve({ id, reply });
          return;
        }
        await client.send('Runtime.evaluate', {
          expression: `globalThis.__agyPowertoolsReceive?.(${JSON.stringify(id)},${JSON.stringify(reply)})`
        });
      },
      async send(method, params = {}) {
        if (closed || wc.isDestroyed?.()) throw new Error('Renderer closed');
        if (method === 'Page.enable') return {};
        if (method === 'Page.getFrameTree') return { frameTree: { frame: { id: frameId } } };
        if (method === 'Page.addScriptToEvaluateOnNewDocument') {
          const source = String(params?.source || '');
          let scripts = newDocScriptsByWc.get(wc);
          if (kind === 'wc' && source) {
            ensureDocScriptHook(wc);
            if (!scripts) {
              scripts = new Map();
              newDocScriptsByWc.set(wc, scripts);
            }
          }
          let id = `el-${frameId}`;
          let seq = 0;
          while (scripts?.has(id)) {
            seq += 1;
            id = `el-${frameId}-${seq}`;
          }
          if (scripts && source) {
            scripts.set(id, { source, execTarget });
            sessionDocScriptIds.add(id);
          }
          return { identifier: id };
        }
        if (method === 'Page.removeScriptToEvaluateOnNewDocument') {
          const id = String(params?.identifier || '');
          newDocScriptsByWc.get(wc)?.delete(id);
          sessionDocScriptIds.delete(id);
          return {};
        }
        if (method === 'Runtime.enable') {
          let ctxOrigin = '';
          try {
            const rawUrl = kind === 'frame' ? (frame?.url || '') : (wc.getURL?.() || '');
            ctxOrigin = rawUrl ? new URL(rawUrl).origin : '';
          } catch {}
          emitEvent({
            method: 'Runtime.executionContextCreated',
            params: { context: { id: 1, origin: ctxOrigin, auxData: { frameId, isDefault: true } } }
          });
          return {};
        }
        if (method === 'Runtime.addBinding') {
          if (params?.name === '__agyPowertoolsHost' && kind === 'wc') {
            bindingReceivers.set(wcId, emitEvent);
          }
          return {};
        }
        if (method === 'Runtime.evaluate') {
          const expr = String(params?.expression || '');
          const wantValue = Boolean(params?.returnByValue);
          const safeExpr = wantValue ? expr : `${expr}\n;void 0;`;
          try {
            const value = await execTarget.executeJavaScript(safeExpr, true);
            return { result: { value } };
          } catch (err) {
            return { exceptionDetails: { text: err?.message || String(err) } };
          }
        }
        return {};
      }
    };
    return client;
  };

  const discoverCache = createNativeDeclarationCache({
    directory: join(dataDir, 'native-components'),
    ...(typeof fallbackMainFetch === 'function' ? { request: fallbackMainFetch } : {})
  });
  const discover = async (origin, options = {}) => {
    try {
      const names = await discoverCache(origin, {
        ...options,
        ...(typeof fallbackMainFetch === 'function' ? { preferFallback: false } : {})
      });
      if (Array.isArray(names) && names.length) return names;
    } catch {}
    if (typeof options.fallbackFetch === 'function') {
      const res = await options.fallbackFetch(origin, {});
      if (res?.source) return declaredNativeNames(res.source);
    }
    throw new Error('Failed to discover native component declarations');
  };

  return {
    registerHandlers,
    listTargets,
    connect,
    discover,
    setSyncHandler(fn) {
      if (typeof fn === 'function') syncHandler = fn;
    },
    dispose() {
      for (const [key, entry] of pendingReplies) {
        clearTimeout(entry.timer);
        entry.resolve({ id: entry.id, reply: { error: 'Bridge disposed' } });
        pendingReplies.delete(key);
      }
      bindingReceivers.clear();
    }
  };
}

export function startElectronPowertools({
  electron,
  getHubWindows,
  dataDir = pluginDataDir(),
  defaultLanguage = 'vi',
  projectOverride = DEFAULT_PROJECT_OVERRIDE,
  onStatus = (msg) => console.log('[antigravity-vi]', msg)
} = {}) {
  migrateLegacyPowertoolsData(dataDir);
  const extraCustomI18n = loadViExtras(REPO_DIR);
  const adapter = buildElectronHostAdapter({ electron, getHubWindows, dataDir });
  adapter.registerHandlers();

  const stop = startNativeIntegration({
    parseSessionData,
    dataDir,
    onStatus,
    listTargets: adapter.listTargets,
    connect: adapter.connect,
    discover: adapter.discover,
    defaultLanguage,
    defaultOverrides: { sidebarQuota: true, byomEnabled: true },
    projectOverride,
    readOnlyUpdates: true,
    extraCustomI18n,
    sourcePrelude: SOURCE_PRELUDE,
    scheduleRelaunch: (opts) => scheduleRelaunchWithDebugPort({
      ...opts,
      includeDebugFlag: false,
      pluginDir: REPO_DIR
    }),
    openExternal: (targetUrl) => {
      try {
        const parsed = new URL(String(targetUrl || ''));
        if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return false;
        return electron?.shell?.openExternal?.(parsed.toString()) ?? false;
      } catch {
        return false;
      }
    }
  });

  adapter.setSyncHandler(() => stop.check?.());
  for (const win of electron?.BrowserWindow?.getAllWindows?.() || []) {
    if (win?.webContents && !win.webContents.isDestroyed?.()) {
      const trigger = () => stop.check?.();
      win.webContents.on?.('dom-ready', trigger);
      win.webContents.on?.('did-finish-load', trigger);
      win.webContents.on?.('did-frame-finish-load', trigger);
      win.webContents.on?.('did-navigate', trigger);
    }
  }
  electron?.app?.on?.('will-quit', () => {
    adapter.dispose();
    void stop?.();
  });

  return {
    stop,
    adapter,
    userDataDir: antigravityUserDataDir()
  };
}
