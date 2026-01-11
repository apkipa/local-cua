<script lang="ts">
  import { settingsStore } from "$lib/stores/settings.svelte";
  import {
    RiAddLine,
    RiEditLine,
    RiDeleteBinLine,
  } from "svelte-remixicon";
  import { flip } from "svelte/animate";
  import { slide } from "svelte/transition";
  import { quintOut } from "svelte/easing";
  import AgentEditModal from "./AgentEditModal.svelte";
  import { DEFAULT_NEW_AGENT } from "$lib/constants";
  import type { AgentConfig } from "$lib/types";

  let showEditModal = $state(false);
  let editingIndex: number | null = $state(null);
  let newAgent: AgentConfig = $state({ ...DEFAULT_NEW_AGENT });

  function openAddAgentModal() {
    editingIndex = null;
    newAgent = { ...DEFAULT_NEW_AGENT };
    showEditModal = true;
  }

  function editAgent(index: number) {
    editingIndex = index;
    newAgent = { ...settingsStore.config.agents[index] };
    showEditModal = true;
  }

  function deleteAgent(index: number) {
    if (confirm("确定要删除这个 Agent 吗？")) {
      settingsStore.deleteAgent(index);
      settingsStore.save();
    }
  }

  function getModelInfo(id: string) {
    const model = settingsStore.config.models.find((m) => m.id === id);
    return model ? { name: model.name, isUnknown: false } : { name: "未知模型", isUnknown: true };
  }
</script>

<div class="flex justify-between items-center pl-3 pr-2 pt-2 pb-2">
  <p class="text-lg font-semibold">
    共 {settingsStore.config.agents.length} 个 Agent
  </p>
  <button onclick={openAddAgentModal} class="btn btn-success"
    ><RiAddLine class="text-lg" /> 添加 Agent</button
  >
</div>

<div class="flex flex-col gap-2.5">
  {#each settingsStore.config.agents as agent, index (agent.id || index)}
    <div
      animate:flip={{ duration: 300, easing: quintOut }}
      in:slide={{ duration: settingsStore.isLoaded ? 200 : 0, axis: "y" }}
      out:slide={{ duration: 200, axis: "y" }}
      class="ml-2 mr-2 p-3.75 border border-my-border-300 rounded bg-base-100"
    >
      <div class="flex items-center justify-between mb-2">
        <div class="flex items-center gap-2">
          <input
            type="radio"
            bind:group={settingsStore.config.active_agent}
            value={agent.id}
            onchange={() => {
              settingsStore.setActiveAgent(agent.id);
              settingsStore.save();
            }}
            class="radio radio-primary"
          />
          <h3 class="m-0 font-bold text-lg">
            {agent.name}
          </h3>
        </div>
        <div class="flex gap-2">
          <button
            onclick={() => editAgent(index)}
            class="px-3 py-1 bg-warning text-base-content border-none rounded cursor-pointer hover:bg-warning-focus flex items-center gap-1"
            ><RiEditLine class="text-lg" /> 编辑</button
          >
          <button
            onclick={() => deleteAgent(index)}
            class="px-3 py-1 bg-error text-error-content border-none rounded cursor-pointer hover:bg-error-focus flex items-center gap-1"
            ><RiDeleteBinLine class="text-lg" /> 删除</button
          >
        </div>
      </div>
      <p class="m-[5px_0] text-sm text-gray-500">{agent.description}</p>
      
      <div class="mt-2">
        {#if "Solo" in agent.model_exec_mode}
          <div class="badge badge-info gap-2">
            Solo
          </div>
          <span class="ml-2 text-sm">
            主模型: <span class:text-red-500={getModelInfo(agent.model_exec_mode.Solo.main_model).isUnknown}>{getModelInfo(agent.model_exec_mode.Solo.main_model).name}</span>
          </span>
        {:else}
          <div class="badge badge-secondary gap-2">
            Dual
          </div>
          <span class="ml-2 text-sm">
            主模型: <span class:text-red-500={getModelInfo(agent.model_exec_mode.Dual.main_model).isUnknown}>{getModelInfo(agent.model_exec_mode.Dual.main_model).name}</span> | 
            辅助模型: <span class:text-red-500={getModelInfo(agent.model_exec_mode.Dual.ground_model).isUnknown}>{getModelInfo(agent.model_exec_mode.Dual.ground_model).name}</span>
          </span>
        {/if}
      </div>

      <div class="mt-2">
        {#if agent.chat_mode === "ChatOnly"}
          <div class="badge badge-success gap-2">
            仅聊天
          </div>
        {:else}
          <div class="badge badge-warning gap-2">
            主动输入
          </div>
        {/if}
      </div>
    </div>
  {/each}
</div>

<AgentEditModal
  bind:showModal={showEditModal}
  bind:agent={newAgent}
  bind:editingIndex={editingIndex}
/>
