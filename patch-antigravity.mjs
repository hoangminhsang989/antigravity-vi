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
const PATCH_MARKER = '/* AGY_VI_PATCH_V10 */';

const MAIN_SNIPPET = `
${PATCH_MARKER}
try {
  const _viFs = require('fs');
  const _viHttps = require('https');
  const _viBase = ${JSON.stringify(BASE_DIR)};
  const _viCtxCache = new Map();
  let _viModelMapCache = null;
  let _viModelMapFetchedAt = 0;

  electron_1.ipcMain.on('agy-vi:get-bundle', (event) => {
    try {
      const code = _viFs.readFileSync(_viBase + '/vi-inject.js', 'utf8');
      const dict = JSON.parse(_viFs.readFileSync(_viBase + '/vi-dict.json', 'utf8'));
      event.returnValue = { ok: true, code, dict };
    } catch (err) {
      event.returnValue = { ok: false, error: String(err) };
    }
  });
  electron_1.ipcMain.on('agy-vi:get-dict', (event) => {
    try {
      event.returnValue = JSON.parse(_viFs.readFileSync(_viBase + '/vi-dict.json', 'utf8'));
    } catch {
      event.returnValue = null;
    }
  });
  function _viQueryLs(pathName, body = '{}') {
    return new Promise((resolve) => {
      try {
        const port = languageServer_1.getLsPort?.() || 0;
        const token = authBootstrap_1.getActiveLsCsrfToken?.() || '';
        if (!port || !token) return resolve(null);
        const req = _viHttps.request({
          hostname: '127.0.0.1',
          port: port,
          path: pathName,
          method: 'POST',
          rejectUnauthorized: false,
          headers: {
            'Content-Type': 'application/json',
            'x-codeium-csrf-token': token,
          },
          timeout: 4500,
        }, (res) => {
          let chunks = [];
          res.on('data', (c) => chunks.push(c));
          res.on('end', () => {
            try {
              const str = Buffer.concat(chunks).toString('utf8');
              const idx = str.indexOf('{');
              if (idx !== -1) {
                resolve(JSON.parse(str.slice(idx)));
              } else {
                resolve(null);
              }
            } catch {
              resolve(null);
            }
          });
        });
        req.on('error', () => resolve(null));
        req.on('timeout', () => { req.destroy(); resolve(null); });
        req.write(body);
        req.end();
      } catch {
        resolve(null);
      }
    });
  }
  async function _viGetModelMap() {
    const now = Date.now();
    if (_viModelMapCache && now - _viModelMapFetchedAt < 300000) return _viModelMapCache;
    const res = await _viQueryLs('/exa.language_server_pb.LanguageServerService/GetCommandModelConfigs');
    const map = new Map();
    const walk = (obj) => {
      if (!obj || typeof obj !== 'object') return;
      if (Array.isArray(obj)) { for (const x of obj) walk(x); return; }
      const modelId = obj.modelOrAlias?.model || obj.modelOrAlias?.alias || obj.model;
      const label = obj.label || obj.displayName || obj.display_name;
      if (typeof modelId === 'string' && modelId && typeof label === 'string' && label) {
        map.set(modelId, label);
      }
      for (const k of Object.keys(obj)) {
        if (obj[k] && typeof obj[k] === 'object') walk(obj[k]);
      }
    };
    if (res) {
      walk(res);
      _viModelMapCache = map;
      _viModelMapFetchedAt = now;
    }
    return _viModelMapCache || map;
  }
  electron_1.ipcMain.handle('agy-vi:fetch-quota-direct', async () => {
    try {
      // 1. RetrieveUserQuotaSummary
      let res1 = await _viQueryLs(
        '/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary',
        JSON.stringify({ request: {}, forceRefresh: true })
      );
      if (!res1 || (!res1.groups && !res1.response?.groups && !res1.buckets && !res1.response?.buckets)) {
        res1 = await _viQueryLs(
          '/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary',
          '{}'
        );
      }
      if (res1) {
        const root = res1.response || res1.userQuotaSummary || res1.summary || res1;
        if ((root.groups && root.groups.length > 0) || (root.buckets && root.buckets.length > 0)) {
          try {
            _viFs.writeFileSync(_viBase + '/quota-debug.json', JSON.stringify({ rpc: 'RetrieveUserQuotaSummary', data: res1 }, null, 2), 'utf8');
          } catch {}
          return res1;
        }
      }
      // 2. GetCommandModelConfigs
      const res2 = await _viQueryLs('/exa.language_server_pb.LanguageServerService/GetCommandModelConfigs');
      if (res2) {
        try {
          _viFs.writeFileSync(_viBase + '/quota-debug.json', JSON.stringify({ rpc: 'GetCommandModelConfigs', data: res2 }, null, 2), 'utf8');
        } catch {}
        return res2;
      }
      return await _viQueryLs('/exa.language_server_pb.LanguageServerService/GetUserStatus');
    } catch {
      return null;
    }
  });
  function _viParseTs(ts) {
    if (!ts) return 0;
    if (typeof ts === 'string') return Date.parse(ts) || 0;
    if (typeof ts === 'object') return Number(ts.seconds || 0) * 1000;
    return 0;
  }
  function _viParseDurationMs(d) {
    if (d == null) return null;
    if (typeof d === 'number') return Number.isFinite(d) && d >= 0 ? d : null;
    if (typeof d === 'string') {
      const s = d.trim();
      let m = s.match(/^(-?\\d+(?:\\.\\d+)?)s$/i);
      if (m) return Math.max(0, Math.round(Number(m[1]) * 1000));
      m = s.match(/^(-?\\d+(?:\\.\\d+)?)ms$/i);
      if (m) return Math.max(0, Math.round(Number(m[1])));
      return null;
    }
    if (typeof d === 'object') {
      const sec = Number(d.seconds || 0);
      const nanos = Number(d.nanos || 0);
      if (!Number.isFinite(sec) && !Number.isFinite(nanos)) return null;
      return Math.max(0, Math.round(sec * 1000 + nanos / 1e6));
    }
    return null;
  }
  const _VI_RATES = [
    { model: 'gemini-4-carbon', input: 2, cache: 0.1, output: 10, until: '2026-12-01', next: { input: 4, cache: 0.2, output: 20 } },
    { model: 'gemini-4-argon', input: 2, cache: 0.1, output: 10, until: '2026-12-01', next: { input: 4, cache: 0.2, output: 20 } },
    { model: 'gemini-4-neon', input: 3, cache: 0.15, output: 15 },
    { model: 'gemini-4-hydrogen', input: 1.5, cache: 0.075, output: 7.5 },
    { model: 'claude-opus-5-5', input: 4, cache: 0.2, output: 20 },
    { model: 'claude-sonnet-5-5', input: 2, cache: 0.1, output: 10 },
    { model: 'claude-opus-4-6', input: 5, cache: 0.5, output: 25 },
    { model: 'claude-sonnet-4-6', input: 3, cache: 0.3, output: 15 },
  ];
  function _viPricingKey(label) {
    const raw = String(label || '').trim();
    if (!raw) return '';
    if (/orchestrator/i.test(raw)) {
      if (/hydrogen/i.test(raw)) return 'gemini-4-hydrogen';
      if (/neon/i.test(raw)) return 'gemini-4-neon';
      if (/argon/i.test(raw)) return 'gemini-4-argon';
      if (/carbon/i.test(raw)) return 'gemini-4-carbon';
      return 'gemini-4-carbon';
    }
    return raw.toLowerCase().replace(/\\([^)]*\\)/g, '').trim().replace(/\\s+/g, '-').replace(/(claude-(?:opus|sonnet|haiku)-\\d+)\\.(\\d+)/, '$1-$2');
  }
  function _viEstimateCost(modelLabel, inTok, cacheTok, outTok) {
    const key = _viPricingKey(modelLabel);
    if (!key) return null;
    const rate = _VI_RATES.find((r) => key === r.model || key.startsWith(r.model + '-'));
    if (!rate) return null;
    const today = new Date().toISOString().slice(0, 10);
    const active = (rate.until && rate.next && today >= rate.until) ? rate.next : rate;
    return (inTok * active.input + cacheTok * active.cache + outTok * active.output) / 1e6;
  }
  function _viIsBufferedTailFlush(outTok, streamingMs, durationMs) {
    return Boolean(durationMs > 0 && streamingMs != null && streamingMs < 1500 && (streamingMs / durationMs) < 0.06 && outTok >= 500);
  }
  function _viResolveSpeed(outTok, ttftMs, streamingMs) {
    const dur = ttftMs != null && streamingMs != null ? ttftMs + streamingMs : null;
    const tail = _viIsBufferedTailFlush(outTok, streamingMs, dur);
    const streamed = Boolean(streamingMs != null && streamingMs >= 500 && outTok >= 20 && !tail);
    const tpsDur = streamed ? streamingMs : dur;
    const tps = tpsDur != null && tpsDur > 0 ? Number((outTok * 1000 / tpsDur).toFixed(1)) : null;
    const wholeTps = dur != null && dur > 0 ? Number((outTok * 1000 / dur).toFixed(1)) : null;
    return { dur, tpsDur, tps, wholeTps, isStreamed: streamed };
  }
  function _viRobustPeakTps(rows) {
    if (!rows.length) return null;
    const sustained = rows.filter((r) => r.streamingMs != null && r.streamingMs >= 3000 && r.outTok >= 100 && r.isStreamed);
    const pool = sustained.length ? sustained : rows;
    const maxOf = (arr) => arr.reduce((m, x) => (x.tps > m ? x.tps : m), -Infinity);
    if (pool.length < 5) { const p = maxOf(pool); return Number.isFinite(p) ? p : null; }
    const sorted = pool.map((r) => r.tps).sort((a, b) => a - b);
    const q = (p) => { const pos = (sorted.length - 1) * p; const lo = Math.floor(pos), hi = Math.ceil(pos); return lo === hi ? sorted[lo] : sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo); };
    const q1 = q(0.25), q3 = q(0.75), fence = Math.max(q3 + 1.5 * (q3 - q1), q3 * 1.25);
    const acc = pool.filter((r) => r.tps <= fence || (r.wholeTps != null && r.wholeTps >= r.tps * 0.5));
    const p = acc.length ? maxOf(acc) : sorted[sorted.length - 1];
    return Number.isFinite(p) ? p : null;
  }
  electron_1.ipcMain.handle('agy-vi:fetch-context-direct', async (_ev, hint) => {
    try {
      const all = await _viQueryLs(
        '/exa.language_server_pb.LanguageServerService/GetAllCascadeTrajectories',
        JSON.stringify({ excludeSubtrajectories: true })
      );
      const summaries = all?.trajectorySummaries || all?.trajectory_summaries || {};
      const entries = Object.entries(summaries);
      if (entries.length === 0) return null;

      let targetId = '';
      const hintId = hint?.cascadeId || '';
      const hintTitle = (hint?.title || '').trim();
      const hintTitles = Array.isArray(hint?.titles) ? hint.titles.map((t) => String(t || '').trim()).filter(Boolean) : [];
      if (hintTitle && !hintTitles.includes(hintTitle)) hintTitles.unshift(hintTitle);

      if (hintId && summaries[hintId]) {
        targetId = hintId;
      } else if (hintTitles.length > 0) {
        for (const t of hintTitles) {
          const exact = entries.find(([, v]) => (v?.summary || '').trim() === t);
          if (exact) { targetId = exact[0]; break; }
        }
        if (!targetId) {
          const lowerList = hintTitles.map((t) => t.toLowerCase());
          const ci = entries.find(([, v]) => {
            const s = (v?.summary || '').trim().toLowerCase();
            return s && lowerList.includes(s);
          });
          if (ci) targetId = ci[0];
        }
      }

      if (!targetId) {
        entries.sort((a, b) => _viParseTs(b[1]?.lastModifiedTime || b[1]?.last_modified_time) - _viParseTs(a[1]?.lastModifiedTime || a[1]?.last_modified_time));
        targetId = entries[0][0];
      }

      const summaryObj = summaries[targetId] || {};
      const stepCount = summaryObj.stepCount || summaryObj.step_count || 0;
      const lastModMs = _viParseTs(summaryObj.lastModifiedTime || summaryObj.last_modified_time);
      const hintModelLabel = (hint?.modelLabel || '').trim();
      const stamp = stepCount + ':' + lastModMs + ':' + hintModelLabel;
      const cached = _viCtxCache.get(targetId);
      if (cached && cached.stamp === stamp && !hint?.force) {
        return cached.result;
      }

      const [meta, modelMap] = await Promise.all([
        _viQueryLs(
          '/exa.language_server_pb.LanguageServerService/GetCascadeTrajectoryGeneratorMetadata',
          JSON.stringify({ cascadeId: targetId })
        ),
        _viGetModelMap(),
      ]);
      const list = meta?.generatorMetadata || meta?.generator_metadata || [];
      let latestUsage = null;
      let latestModel = '';
      let latestMaxTokens = 0;
      let totalIn = 0, totalCache = 0, totalOut = 0, totalThink = 0;
      let requestCount = 0, totalCostUsd = 0, hasPriced = false;
      let sumSpeedOut = 0, sumSpeedDur = 0, ttftSum = 0, ttftCount = 0, modelTimeMs = 0;
      let latestTps = null, compactions = 0, prevContextUsed = 0;
      const speedRows = [];

      for (let i = 0; i < list.length; i++) {
        const cm = list[i]?.chatModel || list[i]?.chat_model;
        if (!cm) continue;
        const u = cm?.usage;
        const rawM = u?.responseModel || u?.response_model || cm.model || u?.model || '';
        const resolvedLabel = modelMap.get(rawM) || hintModelLabel || rawM;
        const inTok = Number(u?.inputTokens || u?.input_tokens || 0);
        const cacheTok = Number(u?.cacheReadTokens || u?.cache_read_tokens || 0);
        const cacheWriteTok = Number(u?.cacheWriteTokens || u?.cache_write_tokens || 0);
        const outTok = Number(u?.outputTokens || u?.output_tokens || 0);
        const thinkTok = Number(u?.thinkingOutputTokens || u?.thinking_output_tokens || 0);
        const hasTok = inTok + cacheTok + outTok > 0;
        if (hasTok) {
          requestCount++;
          totalIn += inTok;
          totalCache += cacheTok;
          totalOut += outTok;
          totalThink += thinkTok;
          const used = inTok + cacheTok + cacheWriteTok;
          if (prevContextUsed > 0 && used > 0 && used < prevContextUsed * 0.72 && prevContextUsed - used > 30000) {
            compactions++;
          }
          if (used > 0) prevContextUsed = used;
          const reqCost = _viEstimateCost(resolvedLabel, inTok, cacheTok, outTok);
          if (reqCost != null) { totalCostUsd += reqCost; hasPriced = true; }
          latestUsage = u;
          latestModel = resolvedLabel || rawM;
          const cwMeta = cm?.chatStartMetadata?.contextWindowMetadata || cm?.chat_start_metadata?.context_window_metadata;
          const cwMax = Number(cwMeta?.maxTokens || cwMeta?.max_tokens || 0);
          if (cwMax > 0) latestMaxTokens = cwMax;
        }
        const ttftMs = _viParseDurationMs(cm?.timeToFirstToken ?? cm?.time_to_first_token);
        const streamingMs = _viParseDurationMs(cm?.streamingDuration ?? cm?.streaming_duration);
        if (outTok > 0 && streamingMs != null && streamingMs > 0) {
          const sp = _viResolveSpeed(outTok, ttftMs, streamingMs);
          if (sp.dur != null) modelTimeMs += sp.dur;
          if (ttftMs != null) { ttftSum += ttftMs; ttftCount++; }
          if (sp.tpsDur > 0 && sp.tps != null) {
            sumSpeedOut += outTok;
            sumSpeedDur += sp.tpsDur;
            latestTps = sp.tps;
            speedRows.push({ outTok, streamingMs, isStreamed: sp.isStreamed, tps: sp.tps, wholeTps: sp.wholeTps });
          }
        }
      }

      const avgTps = sumSpeedDur > 0 ? Number((sumSpeedOut * 1000 / sumSpeedDur).toFixed(1)) : null;
      const peakTps = _viRobustPeakTps(speedRows);
      const avgTtftMs = ttftCount > 0 ? Math.round(ttftSum / ttftCount) : null;
      const totalAllIn = totalIn + totalCache;
      const sessionCacheHit = totalAllIn > 0 ? Number((totalCache / totalAllIn * 100).toFixed(1)) : null;
      const latestIn = Number(latestUsage?.inputTokens || latestUsage?.input_tokens || 0);
      const latestCache = Number(latestUsage?.cacheReadTokens || latestUsage?.cache_read_tokens || 0);
      const latestAllIn = latestIn + latestCache;
      const latestCacheHit = latestAllIn > 0 ? Number((latestCache / latestAllIn * 100).toFixed(1)) : null;

      const result = {
        cascadeId: targetId,
        title: summaryObj.summary || '',
        stepCount,
        model: latestModel || hintModelLabel,
        maxTokensFromServer: latestMaxTokens || 0,
        inputTokens: latestIn,
        cacheReadTokens: latestCache,
        cacheWriteTokens: Number(latestUsage?.cacheWriteTokens || latestUsage?.cache_write_tokens || 0),
        outputTokens: Number(latestUsage?.outputTokens || latestUsage?.output_tokens || 0),
        thinkingOutputTokens: Number(latestUsage?.thinkingOutputTokens || latestUsage?.thinking_output_tokens || 0),
        latestCacheHit,
        sessionCacheHit,
        requestCount,
        totalTokensSession: totalAllIn + totalOut,
        totalOutputTokens: totalOut,
        totalThinkingTokens: totalThink,
        avgTps,
        latestTps,
        peakTps,
        avgTtftMs,
        modelTimeMs: modelTimeMs || null,
        costUsd: hasPriced ? Number(totalCostUsd.toFixed(4)) : null,
        compactions,
        matchedBy: (hintId && summaries[hintId]) ? 'id' : (targetId && hintTitles.length > 0 ? 'title_or_recent' : 'recent'),
      };
      _viCtxCache.delete(targetId);
      _viCtxCache.set(targetId, { stamp, result });
      if (_viCtxCache.size > 16) _viCtxCache.delete(_viCtxCache.keys().next().value);
      try {
        _viFs.writeFileSync(_viBase + '/context-debug.json', JSON.stringify({ result, hint, sampleUsage: latestUsage }, null, 2), 'utf8');
      } catch {}
      return result;
    } catch {
      return null;
    }
  });
} catch {}
`;

const PRELOAD_SNIPPET = `
${PATCH_MARKER}
try {
  if (!isRemoteWindow) {
    const _viBundle = electron_1.ipcRenderer.sendSync('agy-vi:get-bundle');
    if (_viBundle && _viBundle.ok && _viBundle.code) {
      const _viInit = eval(_viBundle.code);
      if (typeof _viInit === 'function') {
        _viInit(
          _viBundle.dict,
          () => electron_1.ipcRenderer.sendSync('agy-vi:get-dict'),
          () => electron_1.ipcRenderer.invoke('agy-vi:fetch-quota-direct'),
          (hint) => electron_1.ipcRenderer.invoke('agy-vi:fetch-context-direct', hint)
        );
      }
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
  const chunks = [];
  let currentOffset = 0;

  function cloneAndCollect(node, prefix = '') {
    if (node.files) {
      const outFiles = {};
      for (const key of Object.keys(node.files)) {
        const childPath = prefix ? `${prefix}/${key}` : key;
        outFiles[key] = cloneAndCollect(node.files[key], childPath);
      }
      return { files: outFiles };
    }

    if (node.unpacked) {
      return { ...node };
    }

    const fileBuf = replaceMap.has(prefix)
      ? replaceMap.get(prefix)
      : extractFileBuffer(asar, node);

    const out = {
      ...node,
      size: fileBuf.length,
      offset: String(currentOffset),
    };
    if (node.integrity) {
      out.integrity = computeIntegrity(fileBuf, node.integrity.blockSize || 4194304);
    }
    chunks.push(fileBuf);
    currentOffset += fileBuf.length;
    return out;
  }

  const newHeader = cloneAndCollect(asar.header);
  const headerJsonBuf = Buffer.from(JSON.stringify(newHeader), 'utf8');
  const alignedStrLen = (headerJsonBuf.length + 3) & ~3;
  const padLen = alignedStrLen - headerJsonBuf.length;

  const prefixBuf = Buffer.alloc(16);
  prefixBuf.writeUInt32LE(4, 0);
  prefixBuf.writeUInt32LE(alignedStrLen + 8, 4);
  prefixBuf.writeUInt32LE(alignedStrLen + 4, 8);
  prefixBuf.writeUInt32LE(headerJsonBuf.length, 12);

  const padBuf = Buffer.alloc(padLen, 0);
  return Buffer.concat([prefixBuf, headerJsonBuf, padBuf, ...chunks]);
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

main();
