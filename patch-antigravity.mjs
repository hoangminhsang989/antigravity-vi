#!/usr/bin/env node
import fs from 'fs';
import os from 'os';
import path from 'path';
import crypto from 'crypto';
import { fileURLToPath } from 'url';

const ANTIGRAVITY_DIR = path.join(
  process.env.LOCALAPPDATA || path.join(os.homedir(), 'AppData', 'Local'),
  'Programs',
  'antigravity'
);
const ASAR_PATH = path.join(ANTIGRAVITY_DIR, 'resources', 'app.asar');
const ORIG_PATH = path.join(ANTIGRAVITY_DIR, 'resources', 'app.asar.orig');
const VERSION_PATH = path.join(ANTIGRAVITY_DIR, 'version');
const BASE_DIR = path.dirname(fileURLToPath(import.meta.url)).replace(/\\/g, '/');
const PATCH_MARKER = '/* AGY_VI_PATCH_V11 */';

export const MAIN_SNIPPET = `
${PATCH_MARKER}
try {
  if (process.env.ELECTRON_OZONE_PLATFORM_HINT !== 'headless' && electron_1 && electron_1.app) {
    const _ptFs = require('fs');
    const _ptOs = require('os');
    const _ptPath = require('path');
    const _ptUrl = require('url');
    const _ptBase = ${JSON.stringify(BASE_DIR)};
    const _ptDataDir = _ptPath.join(_ptOs.homedir(), '.gemini', 'antigravity', 'plugin_data', 'agy-powertools');

    // Apply saved Non-TUN App Proxy synchronously before app.whenReady() resolves and LS spawns.
    try {
      const _ptSettingsFile = _ptPath.join(_ptDataDir, 'settings.json');
      if (_ptFs.existsSync(_ptSettingsFile)) {
        const _ptCfg = JSON.parse(_ptFs.readFileSync(_ptSettingsFile, 'utf8'));
        const _ptRawUrl = typeof _ptCfg?.proxyUrl === 'string' ? _ptCfg.proxyUrl.trim() : '';
        if (_ptCfg?.proxyEnabled === true && _ptRawUrl && _ptRawUrl.length <= 256 && !/[\\x00-\\x1f\\x7f\\s'"\`\\\\;$|&<>]/.test(_ptRawUrl)) {
          const _ptParsed = new _ptUrl.URL(_ptRawUrl);
          if (['http:', 'https:', 'socks5:', 'socks5h:'].includes(_ptParsed.protocol) && _ptParsed.hostname) {
            const _ptAuth = _ptParsed.username ? (_ptParsed.username + (_ptParsed.password ? ':' + _ptParsed.password : '') + '@') : '';
            const _ptHost = _ptParsed.hostname.includes(':') && !_ptParsed.hostname.startsWith('[') ? ('[' + _ptParsed.hostname + ']') : _ptParsed.hostname;
            const _ptPort = _ptParsed.port ? (':' + _ptParsed.port) : '';
            const _ptProxyUrl = _ptParsed.protocol + '//' + _ptAuth + _ptHost + _ptPort;
            const _ptRawBypass = typeof _ptCfg?.proxyBypass === 'string' ? _ptCfg.proxyBypass : 'localhost,127.0.0.1,::1';
            const _ptBypassSeen = new Set();
            const _ptBypassList = [];
            for (const item of ['localhost', '127.0.0.1', '::1', ..._ptRawBypass.split(/[,;\\s]+/)]) {
              const c = String(item || '').trim() === '[::1]' ? '::1' : String(item || '').trim();
              if (c && !_ptBypassSeen.has(c.toLowerCase())) { _ptBypassSeen.add(c.toLowerCase()); _ptBypassList.push(c); }
            }
            const _ptBypass = _ptBypassList.join(',');
            const _ptForceH1 = Boolean(_ptCfg?.proxyForceHttp1);
            const _ptSpecKey = _ptProxyUrl + '|' + _ptBypass + '|' + (_ptForceH1 ? 'h1' : 'auto');
            if (!process.env.AGY_POWERTOOLS_PROXY_SPEC) {
              process.env.AGY_POWERTOOLS_PROXY_SPEC = _ptSpecKey;
              process.env.HTTPS_PROXY = process.env.https_proxy = _ptProxyUrl;
              process.env.HTTP_PROXY = process.env.http_proxy = _ptProxyUrl;
              process.env.ALL_PROXY = process.env.all_proxy = _ptProxyUrl;
              process.env.NO_PROXY = process.env.no_proxy = _ptBypass;
              if (_ptForceH1) {
                const _gd = String(process.env.GODEBUG || '').split(',').map((s) => s.trim()).filter(Boolean);
                if (!_gd.includes('http2client=0')) _gd.push('http2client=0');
                process.env.GODEBUG = _gd.join(',');
              }
            }
            const _ptScheme = _ptParsed.protocol === 'socks5h:' ? 'socks5:' : _ptParsed.protocol;
            const _ptChromeServer = _ptScheme + '//' + _ptHost + _ptPort;
            const _ptChromeBypass = _ptBypassList.map((b) => (b === '::1' ? '[::1]' : b)).join(';');
            if (!electron_1.app.commandLine.hasSwitch('proxy-server')) {
              electron_1.app.commandLine.appendSwitch('proxy-server', _ptChromeServer);
            }
            if (!electron_1.app.commandLine.hasSwitch('proxy-bypass-list')) {
              electron_1.app.commandLine.appendSwitch('proxy-bypass-list', _ptChromeBypass);
            }
          }
        }
      }
    } catch {}

    const _ptBridgeHref = _ptUrl.pathToFileURL(_ptPath.join(_ptBase, 'lib', 'electron-bridge.mjs')).href;
    const _ptBridgePromise = import(_ptBridgeHref)
      .then((mod) => mod.startElectronPowertools({
        electron: electron_1,
        getHubWindows: () => (typeof utils_1 !== 'undefined' && typeof utils_1?.getHubWindows === 'function' ? utils_1.getHubWindows() : []),
        dataDir: _ptDataDir,
      }))
      .catch((err) => {
        try { console.error('[antigravity-vi] Powertools bridge boot failed:', err); } catch {}
        return null;
      });
    electron_1.ipcMain.on('agy-pt:frame-ready', async () => {
      try {
        const res = await _ptBridgePromise;
        res?.stop?.check?.();
      } catch {}
    });
  }
} catch {}
`;

export const PRELOAD_SNIPPET = `
${PATCH_MARKER}
try {
  if (electron_1 && electron_1.contextBridge && electron_1.ipcRenderer) {
    electron_1.contextBridge.exposeInMainWorld('__agyPtBridge', {
      rpc: (raw) => electron_1.ipcRenderer.invoke('agy-pt:rpc', raw),
    });
    const _ptNotifyReady = () => {
      try { electron_1.ipcRenderer.send('agy-pt:frame-ready'); } catch {}
    };
    if (typeof document !== 'undefined') {
      if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', _ptNotifyReady, { once: true });
      } else {
        _ptNotifyReady();
      }
    }
    if (typeof window !== 'undefined') {
      window.addEventListener('load', _ptNotifyReady, { once: true });
    }
  }
} catch {}
`;

function readAsar(asarPath) {
  const buf = fs.readFileSync(asarPath);
  if (buf.length < 16) {
    throw new Error(`Invalid ASAR file (too small): ${asarPath}`);
  }
  const headerJsonSize = buf.readUInt32LE(12);
  const headerPickleSize = buf.readUInt32LE(4);
  const dataOffset = 8 + headerPickleSize;
  const headerStr = buf.subarray(16, 16 + headerJsonSize).toString('utf8');
  const header = JSON.parse(headerStr);
  return { buf, header, dataOffset };
}

function getFileEntry(header, parts) {
  let cur = header;
  for (const p of parts) {
    if (!cur?.files?.[p]) return null;
    cur = cur.files[p];
  }
  return cur;
}

function extractFileBuffer(asar, entry) {
  const offset = asar.dataOffset + Number(entry.offset);
  return asar.buf.subarray(offset, offset + entry.size);
}

function computeIntegrity(fileBuf, blockSize = 4194304) {
  const hash = crypto.createHash('sha256').update(fileBuf).digest('hex');
  const blocks = [];
  for (let i = 0; i < fileBuf.length; i += blockSize) {
    const slice = fileBuf.subarray(i, Math.min(i + blockSize, fileBuf.length));
    blocks.push(crypto.createHash('sha256').update(slice).digest('hex'));
  }
  if (blocks.length === 0) {
    blocks.push(crypto.createHash('sha256').update(Buffer.alloc(0)).digest('hex'));
  }
  return { algorithm: 'SHA256', hash, blockSize, blocks };
}

function rebuildAsar(asar, replaceMap) {
  const newHeader = JSON.parse(JSON.stringify(asar.header));
  const dataChunks = [];
  let currentOffset = 0;

  function walk(node, relPath) {
    if (!node.files) return;
    for (const name of Object.keys(node.files)) {
      const entry = node.files[name];
      const fullRel = relPath ? `${relPath}/${name}` : name;
      if (entry.files) {
        walk(entry, fullRel);
      } else if (entry.unpacked) {
        continue;
      } else {
        let fileBuf;
        if (replaceMap.has(fullRel)) {
          fileBuf = replaceMap.get(fullRel);
          entry.size = fileBuf.length;
          entry.integrity = computeIntegrity(fileBuf, entry.integrity?.blockSize || 4194304);
        } else {
          fileBuf = extractFileBuffer(asar, entry);
        }
        entry.offset = String(currentOffset);
        dataChunks.push(fileBuf);
        currentOffset += fileBuf.length;
      }
    }
  }

  walk(newHeader, '');

  const jsonBuf = Buffer.from(JSON.stringify(newHeader), 'utf8');
  const paddedJsonLen = (jsonBuf.length + 3) & ~3;
  const headerPickleSize = 8 + paddedJsonLen;
  const headerBuf = Buffer.alloc(8 + headerPickleSize, 0);
  headerBuf.writeUInt32LE(4, 0);
  headerBuf.writeUInt32LE(headerPickleSize, 4);
  headerBuf.writeUInt32LE(4 + paddedJsonLen, 8);
  headerBuf.writeUInt32LE(jsonBuf.length, 12);
  jsonBuf.copy(headerBuf, 16);

  return Buffer.concat([headerBuf, ...dataChunks]);
}

function getAppVersion() {
  try {
    return fs.readFileSync(VERSION_PATH, 'utf8').trim();
  } catch {
    return 'unknown';
  }
}

function checkStatus(targetPath = ASAR_PATH) {
  const asar = readAsar(targetPath);
  const preloadEntry = getFileEntry(asar.header, ['dist', 'preload.js']);
  const mainEntry = getFileEntry(asar.header, ['dist', 'main.js']);
  if (!preloadEntry || !mainEntry) {
    throw new Error('dist/preload.js or dist/main.js not found inside app.asar');
  }
  const preloadStr = extractFileBuffer(asar, preloadEntry).toString('utf8');
  const mainStr = extractFileBuffer(asar, mainEntry).toString('utf8');
  const patched = preloadStr.includes(PATCH_MARKER) && mainStr.includes(PATCH_MARKER);
  const hasAnyPatch = preloadStr.includes('AGY_VI_PATCH_') || mainStr.includes('AGY_VI_PATCH_');
  return {
    patched,
    hasAnyPatch,
    version: getAppVersion(),
    asarPath: targetPath,
    origBackupExists: fs.existsSync(ORIG_PATH),
  };
}

function main() {
  const args = process.argv.slice(2);
  const isCheck = args.includes('--check');
  const ifNeeded = args.includes('--if-needed');
  const force = args.includes('--force');
  const testIdx = args.indexOf('--test-copy');
  const testDest = testIdx !== -1 ? args[testIdx + 1] : null;

  if (isCheck) {
    const status = checkStatus();
    console.log(JSON.stringify(status, null, 2));
    process.exit(status.patched ? 0 : 1);
  }

  const status = checkStatus();
  if (ifNeeded && status.patched && !force) {
    console.log(`[agy-vi] Already patched (v${status.version}).`);
    process.exit(0);
  }

  // Backup unpatched original whenever app.asar is genuinely unpatched (first run or post-update)
  if (!status.hasAnyPatch && !testDest) {
    fs.copyFileSync(ASAR_PATH, ORIG_PATH);
    console.log(`[agy-vi] Backed up original app.asar (v${status.version}) -> app.asar.orig`);
  }

  const sourcePath = status.hasAnyPatch && fs.existsSync(ORIG_PATH) && !testDest ? ORIG_PATH : ASAR_PATH;
  const asar = readAsar(sourcePath);

  const mainEntry = getFileEntry(asar.header, ['dist', 'main.js']);
  const preloadEntry = getFileEntry(asar.header, ['dist', 'preload.js']);
  let mainStr = extractFileBuffer(asar, mainEntry).toString('utf8');
  let preloadStr = extractFileBuffer(asar, preloadEntry).toString('utf8');

  if (!mainStr.includes(PATCH_MARKER)) {
    mainStr += MAIN_SNIPPET;
  }
  if (!preloadStr.includes(PATCH_MARKER)) {
    preloadStr += PRELOAD_SNIPPET;
  }

  const outBuf = rebuildAsar(
    asar,
    new Map([
      ['dist/main.js', Buffer.from(mainStr, 'utf8')],
      ['dist/preload.js', Buffer.from(preloadStr, 'utf8')],
    ])
  );

  if (testDest) {
    fs.writeFileSync(testDest, outBuf);
    const verified = checkStatus(testDest);
    console.log('[agy-vi] Test copy verified:', JSON.stringify(verified));
    process.exit(verified.patched ? 0 : 2);
  }

  const tmpPath = ASAR_PATH + '.vi-tmp';
  fs.writeFileSync(tmpPath, outBuf);
  try {
    fs.renameSync(tmpPath, ASAR_PATH);
  } catch (err) {
    try {
      fs.unlinkSync(tmpPath);
    } catch {}
    throw new Error(
      `Cannot replace app.asar (is Antigravity.exe still running?): ${err.message}`
    );
  }

  const finalStatus = checkStatus();
  console.log('[agy-vi] Patched successfully:', JSON.stringify(finalStatus));
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
