<script setup lang="ts">
import { onBeforeUnmount, onMounted, onUpdated, ref, shallowRef } from "vue";
import FocusLoop from "../../ui/FocusLoop.vue";
import PanelDivider from "./PanelDivider.vue";
import { defaultWidths, type sizes } from "./sizing";

defineProps<{ geometry: ReturnType<typeof sizes>; sidebar: boolean; stage: boolean; listOnly?: boolean; modalStage?: boolean; review?: boolean }>();
defineEmits<{ left: [number]; right: [number]; dismiss: [] }>();

interface RailTooltipState {
  text: string;
  kbd: string;
  top: number;
  offset: number;
  side: "left" | "right";
  multiline?: boolean;
}

const sideEl = ref<HTMLElement>();
const railTip = shallowRef<RailTooltipState | null>(null);
let tipTimer: ReturnType<typeof setTimeout> | null = null;
let tipAnchor: HTMLElement | null = null;

function hideTip() {
  if (tipTimer !== null) {
    clearTimeout(tipTimer);
    tipTimer = null;
  }
  tipAnchor = null;
  railTip.value = null;
}

function onRailOver(event: MouseEvent, side: "left" | "right") {
  const target = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-rail-tip]") : null;
  if (!target) {
    if (tipAnchor) hideTip();
    return;
  }
  if (tipAnchor === target) return;
  hideTip();
  tipAnchor = target;
  tipTimer = setTimeout(() => {
    tipTimer = null;
    if (!tipAnchor || !tipAnchor.isConnected) return;
    const text = tipAnchor.dataset.railTip ?? "";
    if (!text) return;
    const rect = tipAnchor.getBoundingClientRect();
    if (!rect.width && !rect.height) return;
    const top = Math.max(16, Math.min(window.innerHeight - 16, Math.round(rect.top + rect.height / 2)));
    const offset = side === "right"
      ? Math.max(8, Math.round(window.innerWidth - rect.left + 8))
      : Math.max(8, Math.round(rect.right + 8));
    railTip.value = { text, kbd: tipAnchor.dataset.railKbd ?? "", top, offset, side };
  }, 120);
}

function onSideOver(event: MouseEvent) {
  const target = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-session-tip]") : null;
  if (!target || (event.target instanceof Element && event.target.closest(".row-more-btn, .session-popover, .dir-popover"))) {
    if (tipAnchor) hideTip();
    return;
  }
  if (tipAnchor === target) return;
  hideTip();
  tipAnchor = target;
  tipTimer = setTimeout(() => {
    tipTimer = null;
    if (!tipAnchor?.isConnected || !tipAnchor.matches(":hover")) return hideTip();
    const text = tipAnchor.dataset.sessionTip ?? "";
    if (!text) return;
    const rect = tipAnchor.getBoundingClientRect();
    const panelRect = sideEl.value?.getBoundingClientRect() ?? rect;
    if (!rect.width && !rect.height) return;
    if (window.innerWidth - panelRect.right < 180) return;
    const top = Math.round(rect.top + rect.height / 2);
    const offset = Math.max(8, Math.round(panelRect.right + 8));
    railTip.value = { text, kbd: "", top, offset, side: "left", multiline: true };
  }, 180);
}

onMounted(() => {
  window.addEventListener("blur", hideTip);
  window.addEventListener("keydown", hideTip);
  window.addEventListener("resize", hideTip);
});
onUpdated(() => {
  // WebKit 卸载侧栏或替换会话行时可能没有 mouseleave。
  if (tipAnchor && !tipAnchor.isConnected) hideTip();
});
onBeforeUnmount(() => {
  window.removeEventListener("blur", hideTip);
  window.removeEventListener("keydown", hideTip);
  window.removeEventListener("resize", hideTip);
  hideTip();
});
</script>

<template>
  <div class="workbench" :class="{ 'stage-hidden': !stage }">
    <nav :inert="modalStage && stage && !geometry.dockRight" class="rail" aria-label="主导航栏"
         @mouseover="onRailOver($event, 'left')" @mouseleave="hideTip" @pointerdown="hideTip" @click="hideTip" @focusout="hideTip"><slot name="rail" /></nav>
    <button v-if="(sidebar && !geometry.dockLeft && !listOnly) || (stage && !geometry.dockRight)"
            class="shade" aria-label="收起抽屉" tabindex="-1" @click="$emit('dismiss')" />
    <aside v-if="sidebar" ref="sideEl" class="sidebar" :inert="stage && !geometry.dockRight" :class="{ drawer: !geometry.dockLeft && !listOnly }"
           :style="{ width: listOnly ? 'auto' : geometry.side + 'px', flex: listOnly ? '1' : undefined }" aria-label="会话列表"
           @mouseover="onSideOver" @mouseleave="hideTip" @pointerdown="hideTip"
           @wheel.passive="hideTip" @scroll.capture="railTip?.multiline && hideTip()"><slot name="sidebar" /></aside>
    <PanelDivider v-if="sidebar && geometry.dockLeft" :inert="stage && !geometry.dockRight" side="left" :width="geometry.side"
                  :reset-width="defaultWidths.sidebar" :max="geometry.maxLeft" @change="$emit('left', $event)" />
    <section v-show="!listOnly" aria-label="主协调对话流" class="chat"
             :inert="(sidebar && !geometry.dockLeft) || (stage && !geometry.dockRight)"><slot /></section>
    <PanelDivider v-if="stage && geometry.dockRight" side="right" :width="geometry.panel"
                  :reset-width="review ? defaultWidths.review : defaultWidths.stage"
                  :max="geometry.maxRight" @change="$emit('right', $event)" />
    <aside v-if="stage" class="stage" :class="{ drawer: !geometry.dockRight }"
           :style="{ width: geometry.panel + 'px' }" aria-label="协作区">
      <FocusLoop :active="!!modalStage && !geometry.dockRight"><slot name="stage" /></FocusLoop>
    </aside>
    <nav :inert="modalStage && stage && !geometry.dockRight" class="rail right-rail" aria-label="右侧协作导航轨"
         @mouseover="onRailOver($event, 'right')" @mouseleave="hideTip" @pointerdown="hideTip" @click="hideTip" @focusout="hideTip"><slot name="right" /></nav>

    <div v-if="railTip" class="rail-tooltip" :class="{ 'session-tip': railTip.multiline }" aria-hidden="true"
         :style="{ '--tip-center': railTip.top + 'px', [railTip.side]: railTip.offset + 'px' }">
      <span>{{ railTip.text }}</span>
      <kbd v-if="railTip.kbd" class="rail-tooltip-kbd">{{ railTip.kbd }}</kbd>
    </div>
  </div>
</template>
