export const problem = (status, message) => Object.assign(new Error(message), { status });
const record = obj => !!obj && typeof obj === 'object' && !Array.isArray(obj);
const fail = message => { throw problem(400, message); };
const fraction = n => Number.isFinite(n) && n >= 0 && n <= 1;
const position = n => Number.isFinite(n) && Math.abs(n) <= 1e7;

function validateNotes(notes) {
  if (!Array.isArray(notes) || notes.length > 100) fail('每个方案最多支持 100 条批注');
  const ids = new Set();
  return notes.map(note => {
    if (!record(note) || typeof note.id !== 'string' || !note.id || note.id.length > 128 ||
        ids.has(note.id) || !fraction(note.x) || !fraction(note.y) ||
        typeof note.text !== 'string' || !note.text.trim() || note.text.length > 2000) {
      fail('批注需要唯一标识、画框内的坐标和 1 到 2000 个字符');
    }
    const { id, x, y, text } = note;
    ids.add(id);
    return { id, x, y, text };
  });
}

// Whitelist review fields so a patch can never replace a frame's source or identity.
function metadata(value) {
  if (!record(value) || Object.keys(value).some(k => !['status', 'x', 'y', 'notes'].includes(k))) {
    fail('无效的评审数据');
  }
  const result = {};
  if ('status' in value) {
    if (!['adopt', 'reject', 'keep'].includes(value.status)) fail('未知的方案状态');
    result.status = value.status;
  }
  if ('x' in value || 'y' in value) {
    const { x, y } = value;
    if (!(x === null && y === null) && !(position(x) && position(y))) fail('无效的画框位置');
    Object.assign(result, { x, y });
  }
  if ('notes' in value) result.notes = validateNotes(value.notes);
  return result;
}

export function parseState(text) {
  if (text === null) return Object.create(null);
  try {
    const state = JSON.parse(text);
    if (state?.version !== 1 || !record(state.frames)) throw new Error();
    const map = Object.create(null);
    for (const [id, item] of Object.entries(state.frames)) map[id] = metadata(item);
    return map;
  } catch {
    throw problem(422, '无法读取 .html-canvas/state.json，请检查数据格式。原文件已保留。');
  }
}

export function applyChanges(board, state, patch) {
  if (!record(patch) || Object.keys(patch).some(key => !['revision', 'changes'].includes(key)) ||
      typeof patch.revision !== 'string' || !Array.isArray(patch.changes) ||
      !patch.changes.length) fail('无效的修改列表');
  if (board.revision !== patch.revision) throw problem(409, '画布有新改动，请刷新后重试');
  if (patch.changes.length > board.frames.length) fail('无效的修改列表');
  const ids = new Set(board.frames.map(frame => frame.id));
  const next = Object.assign(Object.create(null), state);
  for (const entry of patch.changes) {
    if (!record(entry) || !ids.delete(entry.id)) fail('方案不存在或重复');
    const { id, ...values } = entry;
    if (!Object.keys(values).length) fail('没有要保存的修改');
    next[id] = { ...state[id], ...metadata(values) };
  }
  return next;
}

function safe(value) {
  return String(value).replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ')
    .replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
}

export function feedback(board) {
  const labels = { adopt: '采纳', reject: '弃用', keep: '保留' };
  const lines = ['# ' + safe(board.name), '', '批注坐标从画框左上角起算，依次为横向和纵向百分比。', ''];
  for (const frame of board.frames) {
    const path = safe(frame.id).replaceAll('`', '&#96;');
    lines.push(`## ${labels[frame.status]} [${frame.status}] · \`${path}\``);
    if (frame.title) lines.push('', safe(frame.title));
    const parents = Array.isArray(frame.parents) && frame.parents.length ? frame.parents : (frame.parent ? [frame.parent] : []);
    if (parents.length) lines.push('', '基于 ' + parents.map(safe).join(', '));
    if (frame.notes.length) lines.push('');
    for (const note of frame.notes) {
      lines.push(`- (${Math.round(note.x * 100)}%, ${Math.round(note.y * 100)}%) ${safe(note.text)}`);
    }
    lines.push('');
  }
  return lines.join('\n');
}
