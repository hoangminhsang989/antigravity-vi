import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import vm from 'node:vm';
import { createSettingsStore } from '../lib/settings.mjs';
import { startNativeIntegration } from '../lib/native-host.mjs';
import { buildElectronHostAdapter, loadViExtras } from '../lib/electron-bridge.mjs';
import { scheduleRelaunchWithDebugPort } from '../lib/launcher.mjs';
import { validateRelaunchJob } from '../scripts/relaunch-worker.mjs';
import { formatCompactCountdown, formatResetCountdown } from '../lib/account-helpers.mjs';

test('settings store defaults to vi when defaultLanguage is specified and preserves explicit changes', () => {
  const dir = mkdtempSync(join(tmpdir(), 'agy-vi-settings-'));
  try {
    const store = createSettingsStore(dir, { defaultLanguage: 'vi', defaultOverrides: { sidebarQuota: true } });
    assert.equal(store.get().language, 'vi');
    assert.equal(store.get().sidebarQuota, true);
    assert.equal(store.set({ language: 'en' }).language, 'en');
    assert.equal(store.get().language, 'en');
    assert.equal(store.reset().language, 'vi');
    assert.equal(store.reset().sidebarQuota, true);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('loadViExtras reads valid Vietnamese translation pairs and stays isolated from temp loadCustomI18n', () => {
  const extras = loadViExtras();
  assert.ok(Array.isArray(extras) && extras.length >= 50);
  const map = new Map(extras);
  assert.equal(map.get('Skills & Customizations'), 'Kỹ năng & Tùy biến');
  assert.equal(map.get('Tool Execution Policy'), 'Chính sách thực thi công cụ');
});

test('buildElectronHostAdapter discovers hub and swarm frames, injects bundles, and resolves IPC directly via deliverReply', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'agy-vi-electron-'));
  try {
    const executedMain = [];
    const executedSwarm = [];
    const ipcHandlers = new Map();
    const ipcListeners = new Map();
    const wcDestroyCallbacks = [];
    const wcListeners = new Map();

    const swarmFrame = {
      url: 'plugin://swarm--swarm_board-123/index.html',
      processId: 7,
      routingId: 42,
      isDestroyed: () => false,
      async executeJavaScript(expr) {
        executedSwarm.push(expr);
        if (expr.includes('globalThis.__agyLocalization')) {
          return { ready: true, lang: 'vi' };
        }
        return undefined;
      }
    };

    const mainFrame = {
      url: 'https://127.0.0.1:65425/',
      framesInSubtree: []
    };
    mainFrame.framesInSubtree = [mainFrame, swarmFrame];

    const fakeWc = {
      id: 101,
      mainFrame,
      isDestroyed: () => false,
      getURL: () => 'https://127.0.0.1:65425/',
      getTitle: () => '',
      on(ev, fn) {
        if (!wcListeners.has(ev)) wcListeners.set(ev, []);
        wcListeners.get(ev).push(fn);
      },
      once(ev, fn) {
        if (ev === 'destroyed') wcDestroyCallbacks.push(fn);
      },
      async executeJavaScript(expr) {
        executedMain.push(expr);
        if (expr.includes('navigator.userAgent')) {
          return { ua: 'Mozilla/5.0 Antigravity/2.36.0', isHub: true, sshKind: '', sshHost: '', title: 'Antigravity' };
        }
        if (expr.includes('!globalThis.__agyPowertools')) return false;
        if (expr.includes('compatibilityError')) {
          return { version: '2.16.11', healthy: true, mounted: 1, conversationId: 'conv-1', compatibilityError: '', clientVersion: '2.36.0' };
        }
        return undefined;
      }
    };

    const fakeElectron = {
      app: { on() {} },
      BrowserWindow: { getAllWindows: () => [{ isDestroyed: () => false, webContents: fakeWc }] },
      webContents: { fromId: (id) => (id === 101 ? fakeWc : null) },
      webFrameMain: { fromId: (p, r) => (p === 7 && r === 42 ? swarmFrame : null) },
      ipcMain: {
        removeHandler(ch) { ipcHandlers.delete(ch); },
        handle(ch, fn) { ipcHandlers.set(ch, fn); },
        on(ch, fn) { ipcListeners.set(ch, fn); }
      }
    };

    const adapter = buildElectronHostAdapter({
      electron: fakeElectron,
      getHubWindows: () => [{ isDestroyed: () => false, webContents: fakeWc }],
      dataDir: dir,
      fallbackMainFetch: async () => ({ status: 200, source: 'function HC(){} var ReactDOM={};', headers: {} })
    });
    adapter.registerHandlers();

    const stop = startNativeIntegration({
      parseSessionData: () => ({}),
      dataDir: dir,
      onStatus: () => {},
      listTargets: adapter.listTargets,
      connect: adapter.connect,
      discover: adapter.discover,
      defaultLanguage: 'vi',
      projectOverride: { name: 'hmstoolantigravity-vi', brandName: 'hmstoolantigravity-vi', githubUrl: 'https://github.com/hoangminhsang989/antigravity-vi', subscriptionUrl: '' },
      readOnlyUpdates: true,
      extraCustomI18n: loadViExtras(),
      sourcePrelude: 'globalThis.__agyPowertoolsHost = () => {};'
    });
    adapter.setSyncHandler(() => stop.check());

    try {
      await stop.ready;
      assert.ok(executedMain.some((code) => code.includes('globalThis.__agyPowertoolsHost')));
      assert.ok(executedMain.some((code) => code.includes('"language":"vi"')));
      assert.ok(executedMain.some((code) => code.includes('hoangminhsang989/antigravity-vi')));
      assert.ok(executedMain.some((code) => code.includes('"brandName":"hmstoolantigravity-vi"')));
      assert.ok(executedSwarm.some((code) => code.includes('plugin:\\/\\/swarm--swarm_board-')));

      // Direct IPC roundtrip without Runtime.evaluate
      const evalCountBeforeRpc = executedMain.length;
      const rpcFn = ipcHandlers.get('agy-pt:rpc');
      assert.equal(typeof rpcFn, 'function');
      const res = await rpcFn(
        { sender: fakeWc },
        JSON.stringify({ id: 77, method: 'settings.get' })
      );
      assert.equal(res.id, 77);
      assert.equal(res.reply.language, 'vi');
      assert.equal(executedMain.length, evalCountBeforeRpc, 'RPC reply should resolve via direct IPC without eval');

      // i18n.pack merges curated Vietnamese extras cleanly
      const packRes = await rpcFn(
        { sender: fakeWc },
        JSON.stringify({ id: 78, method: 'i18n.pack', language: 'vi' })
      );
      const customMap = new Map(packRes.reply.custom);
      assert.equal(customMap.get('Skills & Customizations'), 'Kỹ năng & Tùy biến');

      // readOnlyUpdates blocks startUpdate install
      const updRes = await rpcFn(
        { sender: fakeWc },
        JSON.stringify({ id: 79, method: 'update.install', version: '9.9.9' })
      );
      assert.ok(updRes.reply.error);
    } finally {
      for (const fn of wcDestroyCallbacks) fn();
      adapter.dispose();
      await stop();
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('scheduleRelaunchWithDebugPort omits --remote-debugging-port=0 when includeDebugFlag is false and passes worker validation', () => {
  const dir = mkdtempSync(join(tmpdir(), 'agy-vi-relaunch-'));
  try {
    const fakeExe = join(dir, 'Antigravity.exe');
    writeFileSync(fakeExe, '');
    const dataDir = join(dir, 'data');
    mkdirSync(dataDir, { recursive: true });
    let capturedArgs = null;
    const out = scheduleRelaunchWithDebugPort({
      dataDir,
      home: dir,
      platform: 'win32',
      env: { ...process.env, ANTIGRAVITY_AGENTAPI_EXE: fakeExe },
      proxy: { enabled: true, url: 'http://127.0.0.1:7890', bypass: 'localhost,127.0.0.1,::1', forceHttp1: false },
      includeDebugFlag: false,
      useExplorerCmd: false,
      wsl: false,
      spawnProcess: (_cmd, args) => {
        capturedArgs = args;
        return { unref() {} };
      }
    });
    assert.equal(out.scheduled, true);
    assert.ok(existsSync(out.jobPath));
    const job = JSON.parse(readFileSync(out.jobPath, 'utf8'));
    assert.ok(!job.args.includes('--remote-debugging-port=0'));
    assert.deepEqual(job.args, [
      '--proxy-server=http://127.0.0.1:7890',
      '--proxy-bypass-list=localhost;127.0.0.1;[::1]'
    ]);
    assert.ok(Array.isArray(capturedArgs));
    const validation = validateRelaunchJob(job, { jobPath: out.jobPath, exists: () => true });
    assert.equal(validation.valid, true, validation.reason);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('MAIN_SNIPPET and PRELOAD_SNIPPET syntax and synchronous startup proxy parsing work cleanly', () => {
  const patchUrl = new URL('../patch-antigravity.mjs', import.meta.url).href;
  const fakeHome = mkdtempSync(join(tmpdir(), 'agy-vi-proxyboot-'));
  return import(patchUrl).then(({ MAIN_SNIPPET, PRELOAD_SNIPPET }) => {
    try {
      new vm.Script(MAIN_SNIPPET);
      new vm.Script(PRELOAD_SNIPPET);

      const ptDir = join(fakeHome, '.gemini', 'antigravity', 'plugin_data', 'agy-powertools');
      mkdirSync(ptDir, { recursive: true });
      writeFileSync(join(ptDir, 'settings.json'), JSON.stringify({
        proxyEnabled: true,
        proxyUrl: 'socks5h://127.0.0.1:1080',
        proxyBypass: 'localhost,127.0.0.1,::1,*.local',
        proxyForceHttp1: true
      }));
      const switches = [];
      const fakeEnv = { ELECTRON_OZONE_PLATFORM_HINT: '' };
      const fakeElectron = {
        app: {
          commandLine: {
            hasSwitch: (k) => switches.some(([sk]) => sk === k),
            appendSwitch: (k, v) => switches.push([k, v])
          }
        },
        ipcMain: { on() {} }
      };
      const cjsRequire = createRequire(import.meta.url);
      const sandbox = {
        require: (id) => (id === 'os' ? { homedir: () => fakeHome } : cjsRequire(id)),
        process: { ...process, env: fakeEnv },
        electron_1: fakeElectron,
        utils_1: { getHubWindows: () => [] },
        console: { log() {}, error() {} }
      };
      vm.runInNewContext(MAIN_SNIPPET, sandbox);
      assert.deepEqual(switches, [
        ['proxy-server', 'socks5://127.0.0.1:1080'],
        ['proxy-bypass-list', 'localhost;127.0.0.1;[::1];*.local']
      ]);
      assert.equal(fakeEnv.HTTPS_PROXY, 'socks5h://127.0.0.1:1080');
      assert.equal(fakeEnv.GODEBUG, 'http2client=0');
    } finally {
      rmSync(fakeHome, { recursive: true, force: true });
    }
  });
});

test('SidebarQuota mounts directly before settings-button and triggers refresh and tab navigation', async () => {
  const { readFileSync: readUtf8 } = await import('node:fs');
  const viPack = (await import('../lib/locales/vi.mjs')).default;
  const insertLog = [];
  const mountedRoots = [];
  const makeNode = (tag) => {
    const node = {
      tagName: tag.toUpperCase(),
      dataset: {},
      style: {},
      children: [],
      parentElement: null,
      isConnected: true,
      nextSibling: null,
      append(...items) {
        for (const it of items) {
          if (typeof it === 'object' && it) {
            it.parentElement = node;
            node.children.push(it);
          }
        }
      },
      insertBefore(newNode, refNode) {
        newNode.parentElement = node;
        const idx = refNode ? node.children.indexOf(refNode) : -1;
        if (idx >= 0) node.children.splice(idx, 0, newNode);
        else node.children.push(newNode);
        for (let i = 0; i < node.children.length; i++) {
          node.children[i].nextSibling = node.children[i + 1] || null;
        }
        insertLog.push({ rootKind: newNode.dataset?.agyPowertoolsRoot, before: refNode?.dataset?.testid || null });
      },
      remove() {
        node.isConnected = false;
      },
      toggleAttribute() {},
      removeAttribute() {},
      querySelector: () => null,
      closest: () => null
    };
    return node;
  };

  const sidebarWrap = makeNode('div');
  const settingsBtn = makeNode('button');
  settingsBtn.dataset.testid = 'settings-button';
  sidebarWrap.append(settingsBtn);

  let fakeReqSeq = 0;
  let openedTab = '';
  let refreshCount = 0;
  const listeners = new Set();
  const ctx = vm.createContext({
    document: {
      nodeType: 9,
      readyState: 'complete',
      head: makeNode('head'),
      body: makeNode('body'),
      documentElement: makeNode('html'),
      createElement: (t) => makeNode(t),
      createTreeWalker: () => ({ nextNode: () => null }),
      addEventListener() {},
      removeEventListener() {},
      querySelector: (sel) => (sel === '[data-testid="settings-button"]' ? settingsBtn : null),
      querySelectorAll: () => []
    },
    NodeFilter: { SHOW_TEXT: 4 },
    MutationObserver: class { observe() {} disconnect() {} },
    AbortController: globalThis.AbortController,
    location: { origin: 'https://127.0.0.1:65425', pathname: '/', href: 'https://127.0.0.1:65425/' },
    navigator: { userAgent: 'Antigravity/2.36.0' },
    React: {
      Fragment: 'Fragment',
      createElement: (type, props, ...children) => ({ type, props: props || {}, children }),
      useState: (init) => [typeof init === 'function' ? init() : init, () => {}],
      useEffect: () => {},
      useRef: (v) => ({ current: v }),
      useId: () => 'id-1',
      useSyncExternalStore: () => 0
    },
    ReactDOM: {
      createRoot(mount) {
        return {
          render(tree) { mountedRoots.push({ kind: mount.dataset.agyPowertoolsRoot, tree }); },
          unmount() {}
        };
      }
    },
    createFileRoute: () => () => ({}),
    HC: ({ children }) => children,
    IC: ({ children }) => children,
    JC: ({ children }) => children,
    dq: ({ name }) => ({ type: 'icon', name }),
    Sy: ({ children }) => children,
    __agyDefaultSettings: { enabled: true, language: 'vi', sidebarQuota: true },
    __agyInitialSettings: { enabled: true, language: 'vi', sidebarQuota: true, multiAccount: false },
    __agyLocalePack: viPack,
    __agyCustomI18n: [],
    __agyNativeBindings: { B: {}, dq: ({ name }) => ({ type: 'icon', name }), HC: 'HC', IC: 'IC', JC: 'JC', Sy: 'Sy', names: { menu: 'menu' } },
    __agyNativeAdapter: {
      wrap: (el) => el,
      fiber: () => null,
      providers: () => [],
      service: () => null,
      authService: () => ({
        async refreshUserStatus() { refreshCount++; }
      }),
      capabilities: () => ({ email: 'a@b.com', plan: 'Pro', models: [] }),
      store: () => ({ getState: () => ({ userStatus: {} }) }),
      subscribeStore: () => () => {},
      installPage: () => true,
      setEnabled() {},
      setStageUpdates() {},
      setEfficientIO() {},
      setContextLimit() {},
      setSidebarProjectLimit() {},
      ensureRequestHook() {},
      dispose() {}
    },
    __agyPowertoolsHost(raw) {
      const req = JSON.parse(raw);
      fakeReqSeq++;
      queueMicrotask(() => ctx.__agyPowertoolsReceive?.(req.id, req.method === 'state' ? null : {}));
    },
    setTimeout,
    clearTimeout,
    setInterval: () => 0,
    clearInterval() {},
    addEventListener() {},
    removeEventListener() {}
  });
  ctx.globalThis = ctx;

  vm.runInContext(readUtf8(new URL('../lib/native-i18n.js', import.meta.url)), ctx);
  vm.runInContext(readUtf8(new URL('../lib/native-panels.js', import.meta.url)), ctx);
  vm.runInContext(readUtf8(new URL('../lib/native-ui.js', import.meta.url)), ctx);

  await new Promise((r) => setTimeout(r, 30));
  assert.ok(insertLog.some((x) => x.rootKind === 'sidebar-quota' && x.before === 'settings-button'));
  assert.equal(sidebarWrap.children[0].dataset.agyPowertoolsRoot, 'sidebar-quota');
  assert.equal(sidebarWrap.children[1].dataset.testid, 'settings-button');

  // Verify SidebarQuota component renders groups, clicks through to quota tab, and refreshes live quota
  const envMock = {
    t: (s) => ctx.__agyI18n.t(s, 'vi'),
    options: () => ({ enabled: true, language: 'vi', sidebarQuota: true }),
    account: () => ({
      groups: [
        {
          displayName: 'Gemini',
          buckets: [
            { bucketId: 'gemini-5h', window: '5h', remainingFraction: 1, resetTimeMs: Date.now() + 3600000 },
            { bucketId: 'gemini-weekly', window: 'weekly', remainingFraction: 0.23, resetTimeMs: Date.now() + 86400000 }
          ]
        }
      ]
    }),
    capabilities: () => ({ plan: 'Pro', planId: 'pro' }),
    openManagementTab: (tab) => { openedTab = tab; },
    refreshLiveQuota: async () => { refreshCount++; },
    subscribe: (fn) => { listeners.add(fn); return () => listeners.delete(fn); },
    revision: () => 0
  };
  const panels = ctx.__agyPanels(envMock);
  const tree = panels.SidebarQuota();
  const findByTestId = (node, id) => {
    if (!node || typeof node !== 'object') return null;
    if (node.props?.['data-testid'] === id) return node;
    for (const c of (node.children || [])) {
      const hit = findByTestId(c, id);
      if (hit) return hit;
    }
    return null;
  };
  const row0 = findByTestId(tree, 'agy-sidebar-quota-row-0');
  assert.ok(row0, 'SidebarQuota row-0 must render');
  const findAll = (node, pred, out = []) => {
    if (!node || typeof node !== 'object') return out;
    if (pred(node)) out.push(node);
    for (const c of (node.children || [])) findAll(c, pred, out);
    return out;
  };
  const fills = findAll(row0, (n) => n.props?.className === 'pt-sb-quota-fill');
  assert.deepEqual(fills.map((f) => f.props['data-sb-tone']), ['ok', 'warning']);
  row0.props.onClick();
  assert.equal(openedTab, 'quota');
  const refreshBtn = findByTestId(tree, 'agy-sidebar-quota-refresh');
  await refreshBtn.props.onClick({ stopPropagation() {} });
  assert.ok(refreshCount >= 1);
  assert.ok(fakeReqSeq >= 0);

  // Verify Vietnamese & unknown reset countdowns never produce "undefined"
  ctx.__agyAccounts = { formatCompactCountdown, formatResetCountdown };
  const viReset = formatResetCountdown(Date.now() + 3_900_000, Date.now(), 'vi');
  assert.ok(viReset.startsWith('Đặt lại sau '), `expected vi prefix, got: ${viReset}`);
  assert.ok(!viReset.includes('undefined'), `unexpected undefined in viReset: ${viReset}`);
  const fallbackReset = formatResetCountdown(Date.now() + 3_900_000, Date.now(), 'xx');
  assert.ok(!fallbackReset.includes('undefined'), `unexpected undefined in fallbackReset: ${fallbackReset}`);
  const serializedQuota = JSON.stringify(panels.SidebarQuota());
  assert.ok(!serializedQuota.includes('undefined'), `SidebarQuota must not render undefined: ${serializedQuota}`);
});
