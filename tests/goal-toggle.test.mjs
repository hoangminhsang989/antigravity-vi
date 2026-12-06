import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  GOAL_RENDERER_SCRIPT,
  handleGoalRpc,
  preparePromptFile,
  readNoteFile,
  syncSessionRuns,
  workspacePathFromUris
} from '../lib/goal-toggle.mjs';

test('workspacePathFromUris decodes file:/// URI cleanly', () => {
  const decoded = workspacePathFromUris('["file:///e%3A/tool-jai"]');
  assert.equal(decoded, process.platform === 'win32' ? 'e:\\tool-jai' : 'e:/tool-jai');
  assert.equal(workspacePathFromUris(''), null);
});

test('preparePromptFile and syncSessionRuns isolate notes per runId within a session', () => {
  const dir = mkdtempSync(join(tmpdir(), 'agy-vi-goal-'));
  const runsStorePath = join(dir, 'goal-runs.json');
  try {
    const r1 = preparePromptFile({
      sessionId: 'sess-1',
      workspace: dir,
      target: 'C:\\Apps\\Demo',
      task: 'lệnh 1',
      runsStorePath
    });
    assert.equal(r1.ok, true);
    assert.match(r1.runId, /^r-/);
    assert.match(readFileSync(r1.prompt_path, 'utf8'), new RegExp(`Run-ID: ${r1.runId}`));

    // Simulate model writing root note.txt for run 1
    writeFileSync(join(dir, 'note.txt'), 'Kết quả lệnh 1', 'utf8');
    const s1 = syncSessionRuns({ sessionId: 'sess-1', workspace: dir, runsStorePath });
    assert.equal(s1.runs.length, 1);
    assert.equal(s1.runs[0].status, 'done');
    assert.equal(s1.runs[0].hasNote, true);
    assert.equal(s1.runs[0].content, 'Kết quả lệnh 1');

    // Start run 2 in the same session: run 1 keeps its archived note, run 2 has no note yet
    const r2 = preparePromptFile({
      sessionId: 'sess-1',
      workspace: dir,
      task: 'lệnh 2',
      runsStorePath
    });
    const s2 = syncSessionRuns({ sessionId: 'sess-1', workspace: dir, runsStorePath });
    assert.equal(s2.runs.length, 2);
    assert.equal(s2.runs[0].hasNote, true);
    assert.equal(s2.runs[0].content, 'Kết quả lệnh 1');
    assert.equal(s2.runs[1].runId, r2.runId);
    assert.equal(s2.runs[1].status, 'running');
    assert.equal(s2.runs[1].hasNote, false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('handleGoalRpc dispatches orbitGoal.prepare, syncRuns and readNote', () => {
  const dir = mkdtempSync(join(tmpdir(), 'agy-vi-goal-rpc-'));
  const runsStorePath = join(dir, 'goal-runs.json');
  try {
    const res = handleGoalRpc(
      { id: 1, method: 'orbitGoal.prepare', params: { sessionId: 's-rpc', workspace: dir, task: 'kiểm tra' } },
      { runsStorePath }
    );
    assert.equal(res.ok, true);
    assert.equal(res.workspace, dir);

    writeFileSync(join(dir, 'note.txt'), 'OK', 'utf8');
    const synced = handleGoalRpc(
      { id: 2, method: 'orbitGoal.syncRuns', params: { sessionId: 's-rpc', workspace: dir } },
      { runsStorePath }
    );
    assert.equal(synced.ok, true);
    assert.equal(synced.runs[0].content, 'OK');
    assert.equal(readNoteFile(dir).content, 'OK');
    assert.equal(handleGoalRpc({ id: 3, method: 'other.method' }), null);
    assert.match(GOAL_RENDERER_SCRIPT, /orbit_goal_mode_/);
    assert.doesNotThrow(() => new Function(GOAL_RENDERER_SCRIPT));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
