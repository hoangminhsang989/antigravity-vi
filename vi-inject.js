(function (initialDict, reloadDictFn, fetchDirectQuotaFn, fetchDirectContextFn) {
  'use strict';

  const STORAGE_KEY = 'agy_ui_lang';
  const COMPACT_KEY = 'agy_ui_compact';
  const QUOTA_CACHE_KEY = 'agy_quota_cache_v1';
  let activeContextData = null;
  let dict = { exact: {}, placeholders: {}, patterns: [] };
  let compiledPatterns = [];

  function applyDict(parsed) {
    if (!parsed || typeof parsed !== 'object') return;
    dict = {
      exact: parsed.exact || {},
      placeholders: parsed.placeholders || {},
      patterns: Array.isArray(parsed.patterns) ? parsed.patterns : [],
    };
    compiledPatterns = dict.patterns
      .map((p) => {
        try {
          return {
            re: new RegExp(p.regex, typeof p.flags === 'string' ? p.flags : 'i'),
            replace: p.replace,
          };
        } catch {
          return null;
        }
      })
      .filter(Boolean);
  }

  applyDict(initialDict);

  function loadDict() {
    if (typeof reloadDictFn === 'function') {
      try {
        const fresh = reloadDictFn();
        if (fresh) applyDict(fresh);
      } catch {
        // ignore
      }
    }
  }

  function formatDurationText(raw, compact = false, lang = 'vi') {
    let out = String(raw || '').trim();
    if (lang === 'vi') {
      out = compact
        ? out
            .replace(/(\d+)\s*(?:days?|d\b)/gi, '$1ng')
            .replace(/(\d+)\s*(?:hours?|h\b)/gi, '$1g')
            .replace(/(\d+)\s*(?:minutes?|m\b)/gi, '$1p')
            .replace(/(\d+)\s*(?:seconds?|s\b)/gi, '$1s')
        : out
            .replace(/(\d+)\s*(?:days?|d\b)/gi, '$1 ngày')
            .replace(/(\d+)\s*(?:hours?|h\b)/gi, '$1 giờ')
            .replace(/(\d+)\s*(?:minutes?|m\b)/gi, '$1 phút')
            .replace(/(\d+)\s*(?:seconds?|s\b)/gi, '$1 giây');
      return out.replace(/,\s*|\band\b/gi, ' ').replace(/\s+/g, ' ').trim();
    }
    return out;
  }

  function formatPatternTemplate(template, match, lang = 'vi') {
    if (typeof template === 'string') {
      return template.replace(/\$(\d+)/g, (_, i) => match[Number(i)] || '');
    }
    if (!template || typeof template !== 'object') return '';
    if ('group' in template) return match[template.group] || '';
    if (Array.isArray(template.parts)) {
      return template.parts.map((part) => formatPatternTemplate(part, match, lang)).join('');
    }
    if (Array.isArray(template.equals)) {
      return (
        formatPatternTemplate(template.equals[0], match, lang) ===
        formatPatternTemplate(template.equals[1], match, lang)
      );
    }
    if ('when' in template) {
      return formatPatternTemplate(
        formatPatternTemplate(template.when, match, lang) ? template.yes : template.no,
        match,
        lang
      );
    }
    if ('duration' in template) {
      return formatDurationText(
        formatPatternTemplate(template.duration, match, lang),
        Boolean(template.compact),
        lang
      );
    }
    if ('replace' in template && template.word != null) {
      return formatPatternTemplate(template.replace, match, lang).replace(
        new RegExp('\\b' + template.word + '\\b'),
        template.with || ''
      );
    }
    return '';
  }

  const originals = new Map();
  const origAttrMap = new WeakMap();
  let lastPruneAt = 0;

  function pruneDisconnected(force = false) {
    const now = Date.now();
    if (!force && now - lastPruneAt < 3000) return;
    lastPruneAt = now;
    for (const [node] of originals) {
      if (!node.isConnected) originals.delete(node);
    }
  }

  const terminalExcluded =
    '[data-testid*="terminal"]:not([data-testid="overview-panel-row-terminal"]):not([data-testid="aux-pane-terminals-section"]):not([data-testid="toggle-bottom-terminal-panel"]):not([data-testid="bottom-terminal-panel-new"]):not([data-testid="bottom-terminal-panel-close"]):not([data-testid="terminal-add-button"]):not([data-testid="new-tab-card-new-terminal"])';
  const EXCLUDED_SELECTOR = `[data-no-i18n],[data-agy-powertools-root],[data-agy-management-page],[data-testid="planner-response-text"],[data-testid="user-input-step"],[contenteditable],pre,code,kbd,samp,script,style,textarea,input,svg,canvas,math,[data-markdown-root],[data-project-label],.monaco-editor,.monaco-diff-editor,.view-lines,.cm-editor,.cm-content,.xterm,.code-block,.font-mono,.shiki,.hljs,[data-testid*="diff"],[data-testid*="code-viewer"],[data-testid*="file-viewer"],[data-testid*="file-content"],[data-testid*="editor-content"],${terminalExcluded},.post-body,.post-md,#ov-frame,.raw,.raw-pre,.swarm-title`;
  const ATTR_EXCLUDED_SELECTOR = `[data-no-i18n],[data-agy-powertools-root],[data-agy-management-page],[data-testid="planner-response-text"],[data-testid="user-input-step"],pre,code,kbd,samp,script,style,[data-markdown-root],[data-project-label],.monaco-editor,.monaco-diff-editor,.view-lines,.cm-editor,.cm-content,.xterm,.code-block,.font-mono,.shiki,.hljs,[data-testid*="diff"],[data-testid*="code-viewer"],[data-testid*="file-viewer"],[data-testid*="file-content"],[data-testid*="editor-content"],${terminalExcluded},.post-body,.post-md,#ov-frame,.raw,.raw-pre,.swarm-title`;

  const MENU_CONTEXT_SELECTOR = '[role="menu"],[role="menuitem"],[role="menuitemradio"],[role="listbox"],label';
  const CONTROL_CONTEXT_SELECTOR = '[role="menu"],[role="menuitem"],[role="menuitemradio"],[role="listbox"],[role="tab"],[role="radio"],button,label';

  const MENU_ONLY_LABELS = new Set([
    'Project',
    'Sort Conversations',
    'Sort Projects',
    'Auto Pin',
    'Archived Only',
    'Subtitles',
    'Decorations',
  ]);
  const CONTROL_ONLY_LABELS = new Set([
    'Narrow',
    'Wide',
    'Fill',
    'Find',
    'Skip',
    'Create',
    'Ready',
    'Unknown',
    'Preview',
    'Send',
    'Fork',
    'Folders',
    'Download',
    'Dismiss',
    'Decline',
    'Comment',
    'Comments',
    'Connectors',
    'Voices',
    'In',
    'Out',
    'You',
    'Other',
  ]);

  function shouldSkipElement(el) {
    if (!el || el.nodeType !== 1) return false;
    if (el.isContentEditable) return true;
    return Boolean(el.closest && el.closest(EXCLUDED_SELECTOR));
  }

  function isScopeBlocked(trimmed, el) {
    if (!el || !el.closest) return false;
    if (MENU_ONLY_LABELS.has(trimmed) && !el.closest(MENU_CONTEXT_SELECTOR)) return true;
    if (CONTROL_ONLY_LABELS.has(trimmed) && !el.closest(CONTROL_CONTEXT_SELECTOR)) return true;
    return false;
  }

  function translateString(str, isPlaceholder = false, contextEl = null) {
    if (!str) return null;
    const trimmed = str.trim();
    if (!trimmed) return null;
    if (isScopeBlocked(trimmed, contextEl)) return null;

    let translated = null;
    if (isPlaceholder && Object.prototype.hasOwnProperty.call(dict.placeholders, trimmed)) {
      translated = dict.placeholders[trimmed];
    } else if (Object.prototype.hasOwnProperty.call(dict.exact, trimmed)) {
      translated = dict.exact[trimmed];
    } else {
      for (const p of compiledPatterns) {
        const match = trimmed.match(p.re);
        if (match) {
          translated = formatPatternTemplate(p.replace, match, 'vi');
          break;
        }
      }
      if (!translated) {
        const leavingWithBase = trimmed.match(/^(.+?)\.\s*(Leaving on [A-Za-z]+\s+\d+(?:,\s*\d{4})?\.?)$/);
        if (leavingWithBase) {
          const base = dict.exact[leavingWithBase[1]] || dict.exact[leavingWithBase[1] + '.'];
          if (base) {
            const tailMatch = leavingWithBase[2].match(/^Leaving on ([A-Za-z]+\s+\d+(?:,\s*\d{4})?)\.?$/);
            const tail = tailMatch ? `Ngừng hỗ trợ vào ${tailMatch[1]}.` : '';
            if (tail) translated = `${base.replace(/[.。]$/, '')}. ${tail}`;
          }
        }
      }
    }

    if (!translated) return null;
    const leading = str.slice(0, str.indexOf(trimmed));
    const trailing = str.slice(str.indexOf(trimmed) + trimmed.length);
    return leading + translated + trailing;
  }

  function getLang() {
    try {
      return window.localStorage?.getItem(STORAGE_KEY) || 'vi';
    } catch {
      return 'vi';
    }
  }

  function setLang(lang) {
    try {
      window.localStorage?.setItem(STORAGE_KEY, lang);
    } catch {
      // ignore
    }
  }

  function isCompact() {
    try {
      return window.localStorage?.getItem(COMPACT_KEY) === '1';
    } catch {
      return false;
    }
  }

  function setCompact(enabled) {
    try {
      window.localStorage?.setItem(COMPACT_KEY, enabled ? '1' : '0');
    } catch {
      // ignore
    }
    applyCompactCss(enabled);
  }

  function applyCompactCss(enabled) {
    if (!document.documentElement) return;
    if (enabled) {
      if (!document.getElementById('agy-vi-compact-style') && document.head) {
        const style = document.createElement('style');
        style.id = 'agy-vi-compact-style';
        style.textContent = `
          html[data-agy-compact] [data-testid="agent-response"]{line-height:1.4}
          html[data-agy-compact] [data-testid="agent-response"] :is([data-markdown-root],p,li,pre,code,button,.text-base){line-height:1.4}
          html[data-agy-compact] [data-testid="agent-response"] :is(.text-sm,.text-compact){line-height:1.4}
          html[data-agy-compact] [data-testid="agent-response"] :is([data-testid="worked-for-collapsible"],[data-testid="agy-completion-tools-toggle"],[data-testid="tool-group-collapsible"],div.group.min-h-8){min-height:24px;padding-block:2px}
          html[data-agy-compact] [data-testid="agent-response"] [data-testid="cascade-system-message-toolbar"]{gap:4px}
          html[data-agy-compact] [data-testid="cascade-system-message-toolbar"]{line-height:1.4;gap:4px}
          html[data-agy-compact] [data-testid="cascade-system-message-toolbar"] :is([data-markdown-root],p,pre,code,button,.text-base){line-height:1.4}
          html[data-agy-compact] [data-testid="cascade-system-message-toolbar"] :is(p,ul,ol){margin-block:.35em}
          html[data-agy-compact] [data-testid="user-input-step"],html[data-agy-compact] [data-testid="user-input-step"] .text-base{line-height:1.4}
          html[data-agy-compact] [data-testid="agent-response"] [data-markdown-root]{line-height:1.4;gap:0}
          html[data-agy-compact] [data-testid="agent-response"] [data-markdown-root] :is(p,ul,ol,blockquote){margin-block:0}
          html[data-agy-compact] [data-testid="agent-response"] [data-markdown-root] > :not(style) + :not(style){margin-block-start:8px}
          html[data-agy-compact] [data-testid="agent-response"] [data-markdown-root] :is(h1,h2,h3,h4,h5,h6){line-height:1.4}
          html[data-agy-compact] [data-testid="agent-response"] [data-markdown-root] li{margin-block:2px}
          html[data-agy-compact] [data-testid="agent-response"] [data-markdown-root] :is(li,blockquote) > :not(style) + :not(style){margin-block-start:6px}
          @layer theme {
            html[data-agy-compact] [data-testid="agent-response"] [data-markdown-root] :is(h1,h2,h3,h4,h5,h6){margin-block:12px 0!important}
            html[data-agy-compact] [data-testid="agent-response"] [data-markdown-root] blockquote > :first-child{margin-block-start:0!important}
          }
        `;
        document.head.appendChild(style);
      }
      document.documentElement.setAttribute('data-agy-compact', '1');
    } else {
      document.documentElement.removeAttribute('data-agy-compact');
    }
  }

  function processTextNode(node, lang) {
    const parent = node.parentElement;
    if (!parent || shouldSkipElement(parent)) return;

    const current = node.nodeValue;
    if (!current || !current.trim()) return;

    const entry = originals.get(node);
    const original = entry && current === entry.last ? entry.original : current;
    const hit = lang === 'vi' ? translateString(original, false, parent) : null;
    if (hit == null) {
      if (entry && current === entry.last && current !== original) {
        node.nodeValue = original;
      }
      originals.delete(node);
      return;
    }

    if (current !== hit) {
      node.nodeValue = hit;
    }
    originals.set(node, { original, last: hit });
  }

  const TRANSLATABLE_ATTRS = ['placeholder', 'data-placeholder', 'aria-label', 'title'];

  function processElementAttrs(el, lang) {
    if (!el || el.nodeType !== 1) return;
    if (el.closest && el.closest(ATTR_EXCLUDED_SELECTOR)) return;

    let store = origAttrMap.get(el);
    if (!store) {
      store = {};
      origAttrMap.set(el, store);
    }

    for (const attr of TRANSLATABLE_ATTRS) {
      if (!el.hasAttribute(attr)) continue;
      const val = el.getAttribute(attr);
      if (!val || !val.trim()) continue;

      const isPh = attr === 'placeholder' || attr === 'data-placeholder';
      if (!(attr in store)) {
        store[attr] = val;
      } else {
        const prevOrig = store[attr];
        const expectedVi = translateString(prevOrig, isPh, el);
        if (val !== prevOrig && val !== expectedVi) {
          store[attr] = val;
        }
      }

      const orig = store[attr];
      const hit = lang === 'vi' ? translateString(orig, isPh, el) : null;
      const target = hit == null ? orig : hit;
      if (el.getAttribute(attr) !== target) {
        el.setAttribute(attr, target);
      }
    }
  }

  function walkAndTranslate(root, lang) {
    if (!root) return;
    if (root.nodeType === 3) {
      processTextNode(root, lang);
      return;
    }
    if (root.nodeType !== 1 && root.nodeType !== 9) return;
    if (root.nodeType === 1) {
      processElementAttrs(root, lang);
      if (shouldSkipElement(root)) return;
    }

    const walker = document.createTreeWalker(
      root,
      NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
      null
    );
    let cur = walker.nextNode();
    while (cur) {
      if (cur.nodeType === 3) {
        processTextNode(cur, lang);
      } else if (cur.nodeType === 1) {
        processElementAttrs(cur, lang);
      }
      cur = walker.nextNode();
    }
  }

  // ---------------- Quota & Telemetry Panel ----------------
  function loadQuotaCache() {
    try {
      const raw = window.localStorage?.getItem(QUOTA_CACHE_KEY);
      return raw ? JSON.parse(raw) : null;
    } catch {
      return null;
    }
  }

  function saveQuotaCache(data) {
    try {
      window.localStorage?.setItem(QUOTA_CACHE_KEY, JSON.stringify(data));
    } catch {
      // ignore
    }
  }

  function formatResetDelta(isoOrTime, lang = 'vi') {
    if (!isoOrTime) return '';
    let targetMs = 0;
    if (typeof isoOrTime === 'object' && isoOrTime !== null) {
      const sec = Number(isoOrTime.seconds || isoOrTime.seconds_ || 0);
      if (sec > 0) targetMs = sec * 1000;
    } else if (typeof isoOrTime === 'number') {
      targetMs = isoOrTime > 1e11 ? isoOrTime : isoOrTime * 1000;
    } else if (typeof isoOrTime === 'string') {
      targetMs = Date.parse(isoOrTime);
      if (Number.isNaN(targetMs) && /^\d+$/.test(isoOrTime.trim())) {
        const num = Number(isoOrTime.trim());
        targetMs = num > 1e11 ? num : num * 1000;
      }
    }
    if (!targetMs || !Number.isFinite(targetMs)) return '';
    const ms = targetMs - Date.now();
    if (!Number.isFinite(ms) || ms <= 0) return '';
    const totalMin = Math.floor(ms / 60000);
    const d = Math.floor(totalMin / (60 * 24));
    const h = Math.floor((totalMin % (60 * 24)) / 60);
    const m = totalMin % 60;
    if (lang === 'vi') {
      if (d > 0) return `${d}ng ${h}g`;
      if (h > 0) return `${h}g ${m}p`;
      return `${m}p`;
    }
    if (d > 0) return `${d}d ${h}h`;
    if (h > 0) return `${h}h ${m}m`;
    return `${m}m`;
  }

  function formatQuotaDisplayLabel(item, lang) {
    let grp = item.group || 'Model';
    let lbl = item.label || 'Limit';
    if (/gemini/i.test(grp)) grp = 'Gemini';
    else if (/claude|gpt/i.test(grp)) grp = 'Claude & GPT';
    else if (/argon/i.test(grp)) grp = 'Argon';

    if (lang === 'vi') {
      if (/week|tuần/i.test(lbl)) lbl = 'Tuần';
      else if (/(\d+)\s*(-hour|hour|h)/i.test(lbl)) {
        const m = lbl.match(/(\d+)\s*(-hour|hour|h)/i);
        lbl = `${m[1]}h`;
      } else if (/day|ngày/i.test(lbl)) lbl = 'Ngày';
    } else {
      if (/week/i.test(lbl)) lbl = 'Weekly';
      else if (/(\d+)\s*(-hour|hour|h)/i.test(lbl)) {
        const m = lbl.match(/(\d+)\s*(-hour|hour|h)/i);
        lbl = `${m[1]}h`;
      } else if (/day/i.test(lbl)) lbl = 'Daily';
    }
    return `${grp} (${lbl})`;
  }

  function sortQuotaItems(items) {
    function getRank(it) {
      const g = (it.group || '').toLowerCase();
      const l = (it.label || '').toLowerCase();
      const isGemini = g.includes('gemini');
      const isClaudeGpt = g.includes('claude') || g.includes('gpt');
      const isWeek = l.includes('week') || l.includes('tuần');
      const is5h = l.includes('5') || l.includes('hour') || l.includes('h');

      if (isGemini && isWeek) return 1;
      if (isGemini && is5h) return 2;
      if (isGemini) return 3;
      if (isClaudeGpt && isWeek) return 4;
      if (isClaudeGpt && is5h) return 5;
      if (isClaudeGpt) return 6;
      return 10;
    }
    return items.slice().sort((a, b) => getRank(a) - getRank(b));
  }

  function ensureFourQuotaLines(items) {
    if (!Array.isArray(items) || items.length === 0) return items;
    const hasGeminiWeek = items.some((it) => /gemini/i.test(it.group) && /week|tuần/i.test(it.label));
    const hasGemini5h = items.some((it) => /gemini/i.test(it.group) && /5|hour/i.test(it.label));
    const hasCgWeek = items.some((it) => /claude|gpt/i.test(it.group) && /week|tuần/i.test(it.label));
    const hasCg5h = items.some((it) => /claude|gpt/i.test(it.group) && /5|hour/i.test(it.label));

    const result = [...items];
    const geminiEx = items.find((it) => /gemini/i.test(it.group));
    const cgEx = items.find((it) => /claude|gpt/i.test(it.group));

    if (!hasGeminiWeek && geminiEx) {
      result.push({ group: 'Gemini Models', label: 'Weekly limit', pct: 100, resetAt: 0, reset: '' });
    }
    if (!hasGemini5h && geminiEx) {
      result.push({
        group: 'Gemini Models',
        label: '5-hour limit',
        pct: geminiEx.pct,
        resetAt: geminiEx.resetAt || 0,
        reset: geminiEx.reset,
      });
    }
    if (!hasCgWeek && cgEx) {
      result.push({ group: 'Claude and GPT models', label: 'Weekly limit', pct: 100, resetAt: 0, reset: '' });
    }
    if (!hasCg5h && cgEx) {
      result.push({
        group: 'Claude and GPT models',
        label: '5-hour limit',
        pct: cgEx.pct,
        resetAt: cgEx.resetAt || 0,
        reset: cgEx.reset,
      });
    }
    return sortQuotaItems(result);
  }

  function findSettingsAnchor() {
    const candidates = document.querySelectorAll('button, [role="button"], a');
    for (const el of candidates) {
      if (el.closest('[data-no-i18n]')) continue;
      const txt = (el.textContent || '').trim();
      if (txt !== 'Cài đặt' && txt !== 'Settings') continue;
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0 && rect.left < 280 && rect.bottom > window.innerHeight - 140) {
        return el;
      }
    }
    return null;
  }

  function getBarColor(pct) {
    if (pct > 50) return '#22c55e';
    if (pct > 20) return '#f59e0b';
    return '#ef4444';
  }

  function formatTokenCount(n) {
    if (!Number.isFinite(n) || n <= 0) return '0';
    if (n >= 1000000) {
      const m = n / 1000000;
      return `${Number.isInteger(m) ? m : m.toFixed(1).replace(/\.0$/, '')}M`;
    }
    if (n >= 1000) {
      if (n >= 100000) return `${Math.round(n / 1000)}k`;
      return `${(n / 1000).toFixed(1).replace(/\.0$/, '')}k`;
    }
    return String(n);
  }

  function formatDurationMs(ms, lang = 'vi') {
    if (!Number.isFinite(ms) || ms <= 0) return '-';
    if (ms < 1000) return `${Math.round(ms)}ms`;
    const sec = ms / 1000;
    if (sec < 60) return `${sec.toFixed(1).replace(/\.0$/, '')}${lang === 'vi' ? 's' : 's'}`;
    const min = Math.floor(sec / 60);
    const remS = Math.round(sec % 60);
    return `${min}m ${remS}s`;
  }

  function formatCostUsd(val) {
    if (val == null || !Number.isFinite(val)) return '';
    return `$${val.toFixed(val !== 0 && val < 0.01 ? 4 : 2)}`;
  }

  function buildRingSvg(pct, color) {
    const clamped = Math.max(0, Math.min(100, pct || 0));
    const offset = (40.84 * (1 - clamped / 100)).toFixed(2);
    return (
      `<svg width="15" height="15" viewBox="0 0 18 18" style="flex-shrink:0;transform:rotate(-90deg);" aria-hidden="true">` +
      `<circle cx="9" cy="9" r="6.5" fill="none" stroke="currentColor" stroke-opacity="0.2" stroke-width="2.2"></circle>` +
      `<circle cx="9" cy="9" r="6.5" fill="none" stroke="${color}" stroke-width="2.2" stroke-dasharray="40.84" stroke-dashoffset="${offset}" stroke-linecap="round"></circle>` +
      `</svg>`
    );
  }

  function renderQuotaPanel(cacheOverride) {
    const anchor = findSettingsAnchor();
    if (!anchor || !anchor.parentElement) return;

    let panel = document.getElementById('agy-vi-quota-panel');
    if (!panel) {
      panel = document.createElement('div');
      panel.id = 'agy-vi-quota-panel';
      panel.setAttribute('data-no-i18n', 'true');
      Object.assign(panel.style, {
        margin: '6px 8px 4px 8px',
        padding: '8px 10px',
        borderRadius: '8px',
        border: '1px solid rgba(148,163,184,0.22)',
        background: 'rgba(128,128,128,0.08)',
        fontSize: '11px',
        lineHeight: '1.35',
        color: 'inherit',
        userSelect: 'none',
      });
      panel.addEventListener('click', (e) => {
        if (e.target && e.target.closest) {
          if (e.target.closest('#agy-vi-quota-sync')) {
            fetchQuotaDirectly(true);
            fetchContextDirectly(true);
          } else if (e.target.closest('#agy-vi-compact-toggle')) {
            setCompact(!isCompact());
            panel.dataset.renderKey = '';
            renderQuotaPanel();
          }
        }
      });
      anchor.parentElement.insertBefore(panel, anchor);
    } else if (panel.nextElementSibling !== anchor) {
      anchor.parentElement.insertBefore(panel, anchor);
    }

    const lang = getLang();
    const compact = isCompact();
    const data = cacheOverride || loadQuotaCache();
    const ctxKey = activeContextData
      ? `${activeContextData.cascadeId}:${activeContextData.totalTokens}:${activeContextData.maxTokens}:${activeContextData.latestTps}:${activeContextData.sessionCacheHit}:${activeContextData.costUsd}`
      : 'none';
    const renderKey = `${lang}:${compact ? 1 : 0}:${data?.updatedAt || 0}:${data?.items?.length || 0}:${ctxKey}`;
    if (panel.dataset.renderKey === renderKey) {
      return;
    }
    panel.dataset.renderKey = renderKey;
    const title = lang === 'vi' ? 'Quota & Phiên' : 'Quota & Session';
    const compactTip =
      lang === 'vi'
        ? compact
          ? 'Bố cục gọn: Đang bật (nhấn để về mặc định)'
          : 'Bố cục gọn: Đang tắt (nhấn để thu gọn dòng)'
        : compact
          ? 'Compact layout: On (click to disable)'
          : 'Compact layout: Off (click to enable)';

    function buildContextRowHtml() {
      if (!activeContextData) return '';
      const total = activeContextData.totalTokens || 0;
      const maxTok = activeContextData.maxTokens || 1000000;
      const pctRaw = maxTok > 0 ? (total / maxTok) * 100 : 0;
      const pctText = pctRaw >= 10 || pctRaw === 0 ? `${Math.round(pctRaw)}%` : `${pctRaw.toFixed(1)}%`;
      const ringColor = pctRaw >= 95 ? '#ef4444' : pctRaw >= 80 ? '#f59e0b' : '#22c55e';
      const ctxLabel = lang === 'vi' ? 'Context' : 'Context';

      const cacheHit = activeContextData.latestCacheHit ?? activeContextData.sessionCacheHit;
      const liveSpeed = activeContextData.latestTps ?? activeContextData.avgTps;
      const costStr = formatCostUsd(activeContextData.costUsd);
      const reqCount = activeContextData.requestCount || 0;

      const tipLines = [];
      if (activeContextData.title) tipLines.push(activeContextData.title);
      if (activeContextData.model) tipLines.push(`Model: ${activeContextData.model}`);
      tipLines.push(
        `Input: ${formatTokenCount(activeContextData.inputTokens)} | Cache: ${formatTokenCount(activeContextData.cacheReadTokens)} | Output: ${formatTokenCount(activeContextData.outputTokens)}`
      );
      if (activeContextData.latestCacheHit != null || activeContextData.sessionCacheHit != null) {
        tipLines.push(
          `Cache Hit: ${activeContextData.latestCacheHit ?? '-'}% (${lang === 'vi' ? 'lượt cuối' : 'last'}) · ${activeContextData.sessionCacheHit ?? '-'}% (${lang === 'vi' ? 'cả phiên' : 'session'})`
        );
      }
      if (liveSpeed != null || activeContextData.peakTps != null) {
        tipLines.push(
          `${lang === 'vi' ? 'Tốc độ' : 'Speed'}: ${activeContextData.latestTps ?? '-'} tok/s · TB ${activeContextData.avgTps ?? '-'} · Peak ${activeContextData.peakTps ?? '-'} tok/s`
        );
      }
      if (activeContextData.avgTtftMs != null) {
        tipLines.push(
          `TTFT: ${formatDurationMs(activeContextData.avgTtftMs, lang)} · Model time: ${formatDurationMs(activeContextData.modelTimeMs, lang)}`
        );
      }
      if (activeContextData.compactions > 0) {
        tipLines.push(`${lang === 'vi' ? 'Số lần nén context' : 'Compactions'}: ${activeContextData.compactions}`);
      }
      if (costStr) {
        tipLines.push(`${lang === 'vi' ? 'Chi phí API tham chiếu' : 'Est. API cost'}: ${costStr} (${reqCount} req)`);
      }

      const statBadges = [];
      if (cacheHit != null) {
        const cacheColor = cacheHit >= 75 ? '#22c55e' : cacheHit >= 40 ? '#f59e0b' : 'inherit';
        statBadges.push(`<span style="color:${cacheColor};font-weight:600;">Cache ${cacheHit}%</span>`);
      }
      if (liveSpeed != null) {
        const spColor = liveSpeed >= 60 ? '#22c55e' : liveSpeed < 25 ? '#f59e0b' : 'inherit';
        statBadges.push(`<span style="color:${spColor};font-weight:600;">${liveSpeed} tok/s</span>`);
      }
      if (costStr) {
        statBadges.push(`<span style="opacity:0.85;">~${costStr}</span>`);
      } else if (reqCount > 0) {
        statBadges.push(`<span style="opacity:0.7;">${reqCount} req</span>`);
      }

      return (
        `<div title="${tipLines.join('\n').replace(/"/g, '&quot;')}" style="margin-top:6px;padding-top:6px;border-top:1px solid rgba(148,163,184,0.18);">` +
        `<div style="display:flex;justify-content:space-between;align-items:center;gap:6px;font-size:10.5px;">` +
        `<span style="display:inline-flex;align-items:center;gap:5px;opacity:0.9;">${buildRingSvg(pctRaw, ringColor)}<span>${ctxLabel}</span></span>` +
        `<span style="font-weight:600;white-space:nowrap;font-variant-numeric:tabular-nums;">${formatTokenCount(total)} / ${formatTokenCount(maxTok)} (${pctText})</span>` +
        `</div>` +
        (statBadges.length
          ? `<div style="display:flex;justify-content:space-between;align-items:center;gap:6px;margin-top:4px;font-size:10px;opacity:0.9;font-variant-numeric:tabular-nums;">${statBadges.join('<span style="opacity:0.35;">·</span>')}</div>`
          : '') +
        `</div>`
      );
    }

    const headerHtml =
      `<div style="display:flex;justify-content:space-between;align-items:center;font-weight:600;opacity:0.92;">` +
      `<span>📊 ${title}</span>` +
      `<span style="display:flex;align-items:center;gap:5px;">` +
      (data?.updatedAt
        ? `<span style="font-size:10px;opacity:0.55;">${new Date(data.updatedAt).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span>`
        : '') +
      `<button id="agy-vi-compact-toggle" type="button" title="${compactTip}" style="background:${compact ? 'rgba(34,197,94,0.18)' : 'none'};border:1px solid ${compact ? 'rgba(34,197,94,0.45)' : 'transparent'};border-radius:4px;color:inherit;cursor:pointer;padding:0 3px;font-size:11px;opacity:${compact ? '1' : '0.68'};line-height:1.2;">⊟</button>` +
      `<button id="agy-vi-quota-sync" type="button" title="${lang === 'vi' ? 'Đồng bộ ngay' : 'Sync now'}" style="background:none;border:none;color:inherit;cursor:pointer;padding:0 2px;font-size:12px;opacity:0.7;line-height:1;">↻</button>` +
      `</span>` +
      `</div>`;

    if (!data || !Array.isArray(data.items) || data.items.length === 0) {
      panel.innerHTML =
        headerHtml +
        `<div class="agy-quota-empty-msg" style="opacity:0.65;font-size:10.5px;margin-top:4px;">${
          lang === 'vi' ? 'Đang đồng bộ dữ liệu...' : 'Syncing quota...'
        }</div>` +
        buildContextRowHtml();
      return;
    }

    const rowsHtml = data.items
      .slice(0, 4)
      .map((item) => {
        const fullLabel = formatQuotaDisplayLabel(item, lang);
        const color = getBarColor(item.pct);
        const resetFormatted = item.resetTimeRaw
          ? formatResetDelta(item.resetTimeRaw, lang)
          : item.reset || '';
        const resetTxt = resetFormatted ? ` · ${resetFormatted}` : '';
        return (
          `<div style="margin-top:5px;">` +
          `<div style="display:flex;justify-content:space-between;gap:6px;font-size:10.5px;">` +
          `<span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;opacity:0.88;">${fullLabel}</span>` +
          `<span style="font-weight:600;white-space:nowrap;font-variant-numeric:tabular-nums;">${item.pct}%${resetTxt}</span>` +
          `</div>` +
          `<div style="height:4px;border-radius:999px;background:rgba(148,163,184,0.2);overflow:hidden;margin-top:2px;">` +
          `<div style="height:100%;width:${Math.max(0, Math.min(100, item.pct))}%;background:${color};border-radius:999px;transition:width 0.25s ease;"></div>` +
          `</div>` +
          `</div>`
        );
      })
      .join('');

    panel.innerHTML = headerHtml + rowsHtml + buildContextRowHtml();
  }

  function parseQuotaSummary(raw, lang = 'vi') {
    if (!raw) return null;
    const root = raw.response || raw.userQuotaSummary || raw.summary || raw;
    const groups = root.groups || root.group;
    if (Array.isArray(groups) && groups.length > 0) {
      const items = [];
      for (const g of groups) {
        const grpName = g.displayName || g.display_name || g.name || 'Model';
        const buckets = g.buckets || g.bucket || [];
        for (const b of buckets) {
          if (b?.disabled) continue;
          const frac = b.remainingFraction ?? b.remaining_fraction ?? b.remaining?.value;
          if (typeof frac === 'number') {
            const pct = Math.round(frac * 100);
            const resetIso = b.resetTime || b.reset_time || '';
            items.push({
              group: grpName,
              label: b.displayName || b.display_name || b.label || 'Limit',
              pct,
              resetTimeRaw: resetIso,
              reset: formatResetDelta(resetIso, lang),
            });
          }
        }
      }
      if (items.length > 0) return items;
    }

    const rootBuckets = root.buckets || root.bucket;
    if (Array.isArray(rootBuckets) && rootBuckets.length > 0) {
      const items = [];
      for (const b of rootBuckets) {
        if (b?.disabled) continue;
        const frac = b.remainingFraction ?? b.remaining_fraction ?? b.remaining?.value;
        if (typeof frac === 'number') {
          const pct = Math.round(frac * 100);
          const resetIso = b.resetTime || b.reset_time || '';
          items.push({
            group: b.groupName || b.group || 'Model',
            label: b.displayName || b.display_name || b.label || 'Limit',
            pct,
            resetTimeRaw: resetIso,
            reset: formatResetDelta(resetIso, lang),
          });
        }
      }
      if (items.length > 0) return items;
    }

    return null;
  }

  function extractQuotaNodes(obj, out) {
    if (!obj || typeof obj !== 'object') return;
    if (Array.isArray(obj)) {
      for (const x of obj) extractQuotaNodes(x, out);
      return;
    }
    const qi = obj.quotaInfo || obj.quota_info;
    const frac = qi?.remainingFraction ?? qi?.remaining_fraction;
    if (typeof frac === 'number') {
      out.push({
        name: obj.label || obj.displayName || obj.display_name || obj.modelOrAlias?.model || obj.model || 'Model',
        pct: Math.round(frac * 100),
        resetTime: qi.resetTime || qi.reset_time || '',
      });
    }
    for (const k of Object.keys(obj)) {
      if (obj[k] && typeof obj[k] === 'object') extractQuotaNodes(obj[k], out);
    }
  }

  let isFetchingQuota = false;
  async function fetchQuotaDirectly(manual = false) {
    if (isFetchingQuota || typeof fetchDirectQuotaFn !== 'function') return;
    isFetchingQuota = true;
    const syncIcon = document.getElementById('agy-vi-quota-sync');
    if (syncIcon) syncIcon.textContent = '⏳';
    try {
      const raw = await fetchDirectQuotaFn();
      const lang = getLang();
      if (raw) {
        let items = parseQuotaSummary(raw, lang);
        if (!items) {
          const found = [];
          extractQuotaNodes(raw, found);
          if (found.length > 0) {
            items = [];
            const gemini = found.filter((x) => /gemini/i.test(x.name));
            const claudeGpt = found.filter((x) => /claude|gpt/i.test(x.name));
            if (gemini.length > 0) {
              const minG = gemini.reduce((a, b) => (a.pct <= b.pct ? a : b));
              items.push({
                group: 'Gemini Models',
                label: '5-hour limit',
                pct: minG.pct,
                resetTimeRaw: minG.resetTime,
                reset: formatResetDelta(minG.resetTime, lang),
              });
            }
            if (claudeGpt.length > 0) {
              const minC = claudeGpt.reduce((a, b) => (a.pct <= b.pct ? a : b));
              items.push({
                group: 'Claude and GPT models',
                label: '5-hour limit',
                pct: minC.pct,
                resetTimeRaw: minC.resetTime,
                reset: formatResetDelta(minC.resetTime, lang),
              });
            }
          }
        }
        if (items && items.length > 0) {
          items = ensureFourQuotaLines(sortQuotaItems(items));
          const payload = { updatedAt: Date.now(), items };
          saveQuotaCache(payload);
          renderQuotaPanel(payload);
          return;
        }
      }
      if (manual && syncIcon) {
        syncIcon.textContent = '!';
        const sub = document.querySelector('#agy-vi-quota-panel .agy-quota-empty-msg');
        if (sub) sub.textContent = lang === 'vi' ? 'Chưa nhận được phản hồi quota từ server' : 'No quota response from server';
        setTimeout(() => {
          syncIcon.textContent = '↻';
        }, 3000);
      }
    } catch {
      if (manual && syncIcon) {
        syncIcon.textContent = '!';
        setTimeout(() => {
          syncIcon.textContent = '↻';
        }, 3000);
      }
    } finally {
      if (syncIcon && syncIcon.textContent === '⏳') syncIcon.textContent = '↻';
      isFetchingQuota = false;
    }
  }

  function getContextWindowLimit(modelStr) {
    let s = String(modelStr || '');
    if (!s || /^\d+$/.test(s)) {
      const modelBtn = document.querySelector('button[aria-label*="model" i], [data-testid*="model" i]');
      if (modelBtn && modelBtn.textContent) s = modelBtn.textContent;
    }
    if (/claude/i.test(s)) return 200000;
    if (/gpt/i.test(s)) return 128000;
    return 1000000;
  }

  function detectActiveSessionHint(force = false) {
    const uuidRe = /([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})/i;
    let cascadeId = '';

    const urlMatch = (window.location.href || '').match(uuidRe);
    if (urlMatch) cascadeId = urlMatch[1];

    if (!cascadeId) {
      const attrEl = document.querySelector('[data-cascade-id], [data-conversation-id], [data-trajectory-id]');
      if (attrEl) {
        const val =
          attrEl.getAttribute('data-cascade-id') ||
          attrEl.getAttribute('data-conversation-id') ||
          attrEl.getAttribute('data-trajectory-id') ||
          '';
        const m = val.match(uuidRe);
        if (m) cascadeId = m[1];
      }
    }

    if (!cascadeId) {
      try {
        for (const store of [window.sessionStorage, window.localStorage]) {
          if (!store) continue;
          for (let i = 0; i < store.length; i++) {
            const k = store.key(i) || '';
            if (/cascade|conversation|active.*chat|selected.*thread/i.test(k)) {
              const v = store.getItem(k) || '';
              const m = v.match(uuidRe);
              if (m) {
                cascadeId = m[1];
                break;
              }
            }
          }
          if (cascadeId) break;
        }
      } catch {}
    }

    const titles = [];
    const pushTitle = (t) => {
      const clean = String(t || '').replace(/\s*[-|]\s*Antigravity.*$/i, '').trim();
      if (clean && clean.length >= 2 && clean.length <= 160 && !titles.includes(clean)) {
        titles.push(clean);
      }
    };

    const activeItems = document.querySelectorAll('[aria-selected="true"], [aria-current="page"], [data-active="true"]');
    for (const el of activeItems) {
      if (el.closest('[data-no-i18n]')) continue;
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      let node;
      while ((node = walker.nextNode())) {
        const entry = originals.get(node);
        if (entry) pushTitle(entry.original);
        pushTitle(node.nodeValue);
      }
      pushTitle(el.textContent);
    }

    const headers = document.querySelectorAll('header h1, header h2, header span, main h1, [role="heading"]');
    for (const el of headers) {
      if (el.closest('[data-no-i18n]')) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0 && rect.top < 110 && rect.left > 200) {
        const firstText = el.firstChild && el.firstChild.nodeType === 3 ? el.firstChild : null;
        if (firstText && originals.has(firstText)) pushTitle(originals.get(firstText).original);
        pushTitle(el.textContent);
      }
    }

    pushTitle(document.title);

    let modelLabel = '';
    const modelBtn = document.querySelector('button[aria-label*="model" i], [data-testid*="model" i]');
    if (modelBtn && modelBtn.textContent) {
      modelLabel = modelBtn.textContent.trim().slice(0, 80);
    }

    return { cascadeId, title: titles[0] || '', titles, modelLabel, force };
  }

  let isFetchingContext = false;
  async function fetchContextDirectly(force = false) {
    if (isFetchingContext || typeof fetchDirectContextFn !== 'function') return;
    isFetchingContext = true;
    try {
      const hint = detectActiveSessionHint(force);
      const res = await fetchDirectContextFn(hint);
      if (res && res.cascadeId) {
        const totalTokens = (res.inputTokens || 0) + (res.cacheReadTokens || 0) + (res.cacheWriteTokens || 0);
        const maxTokens =
          res.maxTokensFromServer && res.maxTokensFromServer >= totalTokens
            ? res.maxTokensFromServer
            : getContextWindowLimit(res.model);
        activeContextData = {
          cascadeId: res.cascadeId,
          title: res.title || '',
          model: res.model || '',
          totalTokens,
          maxTokens,
          inputTokens: res.inputTokens || 0,
          cacheReadTokens: res.cacheReadTokens || 0,
          outputTokens: res.outputTokens || 0,
          latestCacheHit: res.latestCacheHit ?? null,
          sessionCacheHit: res.sessionCacheHit ?? null,
          requestCount: res.requestCount || 0,
          avgTps: res.avgTps ?? null,
          latestTps: res.latestTps ?? null,
          peakTps: res.peakTps ?? null,
          avgTtftMs: res.avgTtftMs ?? null,
          modelTimeMs: res.modelTimeMs ?? null,
          costUsd: res.costUsd ?? null,
          compactions: res.compactions || 0,
        };
        renderQuotaPanel();
      }
    } catch {
      // ignore
    } finally {
      isFetchingContext = false;
    }
  }

  // ---------------- Language Toggle Pill ----------------
  let toggleBtn = null;

  function updateToggleBadge(lang) {
    if (!toggleBtn) return;
    toggleBtn.textContent = lang === 'vi' ? '🌐 VI' : '🌐 EN';
    toggleBtn.title =
      lang === 'vi'
        ? 'Ngôn ngữ giao diện: Tiếng Việt (Nhấn hoặc Ctrl+Shift+L để đổi sang English)'
        : 'UI Language: English (Click or Ctrl+Shift+L to switch to Tiếng Việt)';
  }

  function toggleLanguage() {
    loadDict();
    const next = getLang() === 'vi' ? 'en' : 'vi';
    setLang(next);
    updateToggleBadge(next);
    if (document.body) {
      walkAndTranslate(document.body, next);
      renderQuotaPanel();
    }
  }

  function ensureTogglePill() {
    if (!document.body) return;
    const existing = document.getElementById('agy-vi-lang-toggle');
    if (existing) {
      toggleBtn = existing;
      updateToggleBadge(getLang());
      return;
    }
    const btn = document.createElement('button');
    btn.id = 'agy-vi-lang-toggle';
    btn.type = 'button';
    btn.setAttribute('data-no-i18n', 'true');
    Object.assign(btn.style, {
      position: 'fixed',
      right: '16px',
      bottom: '14px',
      zIndex: '2147483647',
      padding: '4px 10px',
      fontSize: '12px',
      fontWeight: '600',
      fontFamily: 'system-ui, -apple-system, sans-serif',
      borderRadius: '999px',
      border: '1px solid rgba(148,163,184,0.45)',
      background: 'rgba(24,24,27,0.85)',
      color: '#f4f4f5',
      boxShadow: '0 2px 8px rgba(0,0,0,0.28)',
      backdropFilter: 'blur(6px)',
      cursor: 'pointer',
      opacity: '0.85',
      transition: 'opacity 0.15s ease, transform 0.15s ease',
      lineHeight: '1.3',
      userSelect: 'none',
    });
    btn.addEventListener('mouseenter', () => {
      btn.style.opacity = '1';
      btn.style.transform = 'scale(1.04)';
    });
    btn.addEventListener('mouseleave', () => {
      btn.style.opacity = '0.85';
      btn.style.transform = 'scale(1)';
    });
    btn.addEventListener('click', toggleLanguage);
    toggleBtn = btn;
    updateToggleBadge(getLang());
    document.body.appendChild(btn);
  }

  const pendingRoots = new Set();
  let rafScheduled = false;

  function scheduleFlush() {
    if (rafScheduled) return;
    rafScheduled = true;
    const flush = () => {
      rafScheduled = false;
      ensureTogglePill();
      const lang = getLang();
      const roots = Array.from(pendingRoots);
      pendingRoots.clear();
      for (const r of roots) {
        if (r.isConnected) {
          walkAndTranslate(r, lang);
        }
      }
      pruneDisconnected(false);
      renderQuotaPanel();
    };
    if (typeof requestAnimationFrame === 'function') {
      requestAnimationFrame(flush);
    } else {
      setTimeout(flush, 16);
    }
  }

  function init() {
    if (!document.body) {
      setTimeout(init, 50);
      return;
    }
    applyCompactCss(isCompact());
    ensureTogglePill();
    walkAndTranslate(document.body, getLang());
    renderQuotaPanel();

    const observer = new MutationObserver((mutations) => {
      let removedAny = false;
      for (const m of mutations) {
        if (m.type === 'characterData') {
          const p = m.target?.parentElement;
          if (p && !shouldSkipElement(p)) pendingRoots.add(m.target);
        } else if (m.type === 'attributes') {
          if (m.target?.nodeType === 1 && !m.target.closest?.(ATTR_EXCLUDED_SELECTOR)) {
            pendingRoots.add(m.target);
          }
        } else if (m.type === 'childList') {
          if (m.removedNodes && m.removedNodes.length > 0) removedAny = true;
          if (m.target?.nodeType === 1 && shouldSkipElement(m.target)) continue;
          for (const added of m.addedNodes) {
            if (added.nodeType === 1 && shouldSkipElement(added)) continue;
            pendingRoots.add(added);
          }
        }
      }
      if (pendingRoots.size > 0) {
        scheduleFlush();
      } else if (removedAny) {
        pruneDisconnected(false);
      }
    });

    observer.observe(document.body, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: TRANSLATABLE_ATTRS,
    });

    window.addEventListener('keydown', (e) => {
      if (e.ctrlKey && e.shiftKey && (e.key === 'L' || e.key === 'l')) {
        e.preventDefault();
        toggleLanguage();
      }
    });

    let ctxDebounceTimer = null;
    const scheduleContextFetch = (delayMs = 700) => {
      if (ctxDebounceTimer) clearTimeout(ctxDebounceTimer);
      ctxDebounceTimer = setTimeout(() => {
        fetchContextDirectly(false);
      }, delayMs);
    };

    setTimeout(() => {
      fetchQuotaDirectly(false);
      fetchContextDirectly(false);
    }, 1500);
    setInterval(() => {
      fetchQuotaDirectly(false);
    }, 30000);
    setInterval(() => {
      fetchContextDirectly(false);
    }, 12000);
    window.addEventListener('focus', () => {
      fetchQuotaDirectly(false);
      fetchContextDirectly(false);
    });
    window.addEventListener('popstate', () => scheduleContextFetch(400));
    window.addEventListener('hashchange', () => scheduleContextFetch(400));
    document.addEventListener(
      'click',
      (e) => {
        if (e.target && e.target.closest && e.target.closest('[data-no-i18n]')) return;
        scheduleContextFetch(700);
      },
      true
    );
  }

  if (typeof window !== 'undefined' && typeof document !== 'undefined') {
    if (document.readyState === 'loading') {
      window.addEventListener('DOMContentLoaded', init, { once: true });
    } else {
      init();
    }
  }
})
