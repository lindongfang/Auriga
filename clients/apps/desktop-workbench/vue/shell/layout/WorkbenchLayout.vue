<script setup lang="ts">
import PanelDivider from "./PanelDivider.vue";
import type { sizes } from "./sizing";

defineProps<{ geometry: ReturnType<typeof sizes>; sidebar: boolean; stage: boolean; listOnly?: boolean; modalStage?: boolean }>();
defineEmits<{ left: [number]; right: [number]; dismiss: [] }>();
</script>

<template>
  <div class="workbench" :class="{ 'stage-hidden': !stage }">
    <nav :inert="modalStage && stage && !geometry.dockRight" class="rail" aria-label="主导航栏"><slot name="rail" /></nav>
    <button v-if="(sidebar && !geometry.dockLeft && !listOnly) || (stage && !geometry.dockRight)"
            class="shade" aria-label="收起抽屉" tabindex="-1" @click="$emit('dismiss')" />
    <aside v-if="sidebar" class="sidebar" :inert="stage && !geometry.dockRight" :class="{ drawer: !geometry.dockLeft && !listOnly }"
           :style="{ width: listOnly ? 'auto' : geometry.side + 'px', flex: listOnly ? '1' : undefined }" aria-label="会话列表"><slot name="sidebar" /></aside>
    <PanelDivider v-if="sidebar && geometry.dockLeft" :inert="stage && !geometry.dockRight" side="left" :width="geometry.side"
                  :max="geometry.maxLeft" @change="$emit('left', $event)" />
    <section v-show="!listOnly" aria-label="主协调对话流" class="chat"
             :inert="(sidebar && !geometry.dockLeft) || (stage && !geometry.dockRight)"><slot /></section>
    <PanelDivider v-if="stage && geometry.dockRight" side="right" :width="geometry.panel"
                  :max="geometry.maxRight" @change="$emit('right', $event)" />
    <aside v-if="stage" class="stage" :class="{ drawer: !geometry.dockRight }"
           :style="{ width: geometry.panel + 'px' }" aria-label="协作区"><slot name="stage" /></aside>
    <nav :inert="modalStage && stage && !geometry.dockRight" class="rail right-rail" aria-label="右侧协作导航轨"><slot name="right" /></nav>
  </div>
</template>
