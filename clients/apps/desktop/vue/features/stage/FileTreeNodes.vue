<script setup lang="ts">
import type { Entry } from "./files";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

export type ChangeTone = "added" | "modified" | "deleted" | "unknown" | "clean";

export interface TreeFileNode {
  kind: "file";
  name: string;
  path: string;
  entry: Entry;
  tone: ChangeTone;
  additions: number | null;
  deletions: number | null;
}

export interface TreeDirNode {
  kind: "dir";
  name: string;
  path: string;
  children: TreeNode[];
  collapsed: boolean;
  changedCount: number;
  hasAdded: boolean;
  hasModified: boolean;
  hasDeleted: boolean;
}

export type TreeNode = TreeDirNode | TreeFileNode;

defineOptions({ name: "FileTreeNodes" });

defineProps<{
  nodes: readonly TreeNode[];
  activeEntry?: Entry | undefined;
  history?: boolean;
  canQuote: (entry: Entry) => boolean;
}>();

const emit = defineEmits<{
  toggleDir: [path: string];
  openFile: [entry: Entry];
  quoteFile: [path: string];
}>();

function splitPath(path: string) {
  if (!path) return { dir: "", name: "本轮补丁" };
  const idx = path.lastIndexOf("/");
  return idx === -1 ? { dir: "", name: path } : { dir: path.slice(0, idx + 1), name: path.slice(idx + 1) };
}
</script>

<template>
  <template v-for="(node, idx) in nodes" :key="node.kind + ':' + node.path + ':' + idx">
    <div v-if="node.kind === 'dir'" class="ft-dir-block">
      <button type="button" class="ft-dir-row"
              :class="{ 'has-changes': node.changedCount > 0 }"
              :aria-label="'目录 · ' + node.path"
              :aria-expanded="!node.collapsed"
              :title="node.path"
              @click="emit('toggleDir', node.path)">
        <span class="ft-chevron">
          <WorkbenchIcon :name="node.collapsed ? 'chevron-right' : 'chevron-down'" :size="11" />
        </span>
        <span class="ft-dir-ico"><WorkbenchIcon name="folder" :size="13.5" /></span>
        <span class="ft-dir-name">{{ node.name }}</span>
        <span v-if="node.collapsed && node.changedCount > 0" class="ft-dir-dots" aria-hidden="true">
          <span v-if="node.hasAdded" class="ft-dot is-add" />
          <span v-if="node.hasModified" class="ft-dot is-mod" />
          <span v-if="node.hasDeleted" class="ft-dot is-del" />
        </span>
        <span v-if="node.collapsed && node.changedCount > 0" class="ft-dir-count mono">{{ node.changedCount }}</span>
      </button>

      <div v-if="!node.collapsed && node.children.length" class="ft-children">
        <FileTreeNodes :nodes="node.children" :active-entry="activeEntry" :history="history" :can-quote="canQuote"
                       @toggle-dir="emit('toggleDir', $event)"
                       @open-file="emit('openFile', $event)"
                       @quote-file="emit('quoteFile', $event)" />
      </div>
    </div>

    <div v-else class="ft-file-wrap"
         :class="['tone-' + node.tone, { 'is-active': node.entry === activeEntry }]">
      <button type="button" class="ft-file-row"
              :aria-label="node.entry.path || '本轮补丁'"
              :aria-current="node.entry === activeEntry"
              :title="node.entry.path || '本轮补丁'"
              @click="emit('openFile', node.entry)">
        <span class="ft-file-ico"><WorkbenchIcon name="file" :size="13.5" /></span>
        <span class="ft-path">
          <template v-if="history && splitPath(node.entry.path).dir">
            <span class="ft-dir">{{ splitPath(node.entry.path).dir }}</span>
            <span class="ft-name">{{ splitPath(node.entry.path).name }}</span>
          </template>
          <span v-else class="ft-name">{{ node.name }}</span>
        </span>
        <span v-if="node.tone === 'unknown'" class="ft-file-tail">变更类型未知</span>
        <span v-if="(node.additions ?? 0) > 0 || (node.deletions ?? 0) > 0" class="ft-file-tail mono" aria-hidden="true">
          <span v-if="node.additions != null && node.additions > 0" class="tail-add">+{{ node.additions }}</span>
          <span v-if="node.deletions != null && node.deletions > 0" class="tail-del">-{{ node.deletions }}</span>
        </span>
      </button>
      <button v-if="canQuote(node.entry)" type="button" class="tree-at-btn"
              :aria-label="'引用文件 · ' + node.entry.path"
              :title="'引用 @' + node.entry.path + ' 到输入框'"
              @click.stop="emit('quoteFile', node.entry.path)">@</button>
    </div>
  </template>
</template>

<style scoped>
.ft-dir-block {
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.ft-dir-row {
  width: 100%;
  height: 30px;
  padding: 0 8px;
  border-radius: 6px;
  display: flex;
  align-items: center;
  gap: 5px;
  text-align: left;
  color: var(--text-secondary);
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.ft-dir-row.has-changes {
  color: var(--text-primary);
}

.ft-chevron {
  width: 14px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  flex-shrink: 0;
}

.ft-dir-ico {
  display: inline-flex;
  align-items: center;
  color: var(--text-muted);
  flex-shrink: 0;
}

.ft-dir-name {
  font-size: 12.5px;
  font-weight: 500;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ft-dir-dots {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  margin-left: 4px;
  flex-shrink: 0;
}
.ft-dot {
  width: 5.5px;
  height: 5.5px;
  border-radius: 50%;
}
.ft-dot.is-add { background: var(--emerald); }
.ft-dot.is-mod { background: var(--amber); }
.ft-dot.is-del { background: var(--rose); }

.ft-dir-count {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-muted);
  flex-shrink: 0;
}

.ft-children {
  margin-left: 14px;
  padding-left: 7px;
  border-left: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.ft-file-wrap {
  height: 30px;
  padding: 0 6px 0 8px;
  border-radius: 6px;
  display: flex;
  align-items: center;
  gap: 4px;
  transition: background var(--duration-fast) ease;
}
.ft-file-wrap.is-active {
  background: var(--accent-soft);
}

.ft-file-row {
  flex: 1;
  min-width: 0;
  height: 100%;
  display: flex;
  align-items: center;
  gap: 6px;
  text-align: left;
}

.ft-file-ico {
  display: inline-flex;
  align-items: center;
  color: var(--text-muted);
  flex-shrink: 0;
}
.tone-added .ft-file-ico,
.tone-modified .ft-file-ico {
  color: var(--amber);
}
.tone-deleted .ft-file-ico {
  color: var(--rose);
}
.ft-file-wrap.is-active .ft-file-ico {
  color: var(--accent-text);
}

.ft-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 13px;
}

.ft-dir {
  color: var(--text-muted);
  font-size: 12px;
}

.ft-name {
  color: var(--text-secondary);
  font-weight: 500;
}
.tone-deleted .ft-name {
  color: var(--text-muted);
  font-weight: 450;
  text-decoration: line-through;
  text-decoration-thickness: 1px;
}
.ft-file-wrap.is-active .ft-name {
  color: var(--accent-text);
  font-weight: 600;
}

.ft-file-tail {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11.5px;
  font-weight: 500;
  opacity: 0.9;
  flex-shrink: 0;
}
.tail-add {
  color: var(--diff-add-text);
}
.tail-del {
  color: var(--diff-del-text);
}

.tree-at-btn {
  width: 20px;
  height: 20px;
  border-radius: 5px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-family: var(--font-mono);
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-muted);
  opacity: 0;
  flex-shrink: 0;
  transition: opacity 100ms ease, background 100ms ease, color 100ms ease;
}
.ft-file-wrap:focus-within .tree-at-btn {
  opacity: 1;
}

@media (hover: hover) and (pointer: fine) {
  .ft-dir-row:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .ft-file-wrap:hover {
    background: var(--bg-surface-hover);
  }
  .ft-file-wrap:hover .ft-name {
    color: var(--text-primary);
  }
  .ft-file-wrap:hover .tree-at-btn {
    opacity: 1;
  }
  .tree-at-btn:hover {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
}
</style>
