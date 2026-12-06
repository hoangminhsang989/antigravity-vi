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
  workspacePathFromUris
} from '../lib/goal-toggle.mjs';

test('workspacePathFromUris decodes file:/// URI cleanly', () => {
  const decoded = workspacePathFromUris('["file:///e%3A/tool-jai"]');
  assert.equal(decoded, process.platform === 'win32' ? 'e:\\tool-jai' : 'e:/tool-jai');
  assert.equal(workspacePathFromUris(''), null);
});

test('preparePromptFile and readNoteFile handle prompt.txt -> note.txt roundtrip', () => {
  const dir = mkdtempSync(join(tmpdir(), 'agy-vi-goal-'));
  try {
    const prep = preparePromptFile({
      workspace: dir,
      target: 'C:\\Apps\\Demo',
      task: 'phân tích license'
    });
    assert.equal(prep.ok, true);
    assert.equal(prep.prompt_path, join(dir, 'prompt.txt'));
    assert.equal(prep.command, `/goal ${join(dir, 'prompt.txt')}`);
    const written = readFileSync(prep.prompt_path, 'utf8');
    assert.match(written, /\[TICKET SPECIFICATION — EDIT BELOW THIS LINE\]/);
    assert.match(written, /Target: C:\\Apps\\Demo/);
    assert.match(written, /Task: phân tích license/);

    assert.deepEqual(readNoteFile(dir), { ok: true, exists: false });
    writeFileSync(join(dir, 'note.txt'), 'Kết quả xong', 'utf8');
    const note = readNoteFile(dir);
    assert.equal(note.ok, true);
    assert.equal(note.exists, true);
    assert.equal(note.content, 'Kết quả xong');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('handleGoalRpc dispatches orbitGoal.prepare and orbitGoal.readNote', () => {
  const dir = mkdtempSync(join(tmpdir(), 'agy-vi-goal-rpc-'));
  try {
    const res = handleGoalRpc({
      id: 1,
      method: 'orbitGoal.prepare',
      params: { workspace: dir, task: 'kiểm tra' }
    });
    assert.equal(res.ok, true);
    assert.equal(res.workspace, dir);

    writeFileSync(join(dir, 'note.txt'), 'OK', 'utf8');
    const note = handleGoalRpc({
      id: 2,
      method: 'orbitGoal.readNote',
      params: { workspace: dir }
    });
    assert.equal(note.ok, true);
    assert.equal(note.content, 'OK');
    assert.equal(handleGoalRpc({ id: 3, method: 'other.method' }), null);
    assert.match(GOAL_RENDERER_SCRIPT, /orbit_goal_mode_/);
    assert.doesNotThrow(() => new Function(GOAL_RENDERER_SCRIPT));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
