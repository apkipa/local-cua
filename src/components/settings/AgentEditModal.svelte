<script lang="ts">
  import Modal from "../Modal.svelte";
  import { settingsStore } from "$lib/stores/settings.svelte";
  import type { AgentConfig, AgentModelExecuteMode } from "$lib/types";
  import { RiAddLine, RiEditLine, RiCloseLine, RiInformationLine } from "svelte-remixicon";
  import { autoResize } from "$lib/actions/autoResize";
  import { tooltip } from "$lib/actions/tooltip";
  import { toast } from "svelte-sonner";

  let {
    showModal = $bindable(),
    agent = $bindable(),
    editingIndex = $bindable(),
  } = $props<{
    showModal: boolean;
    agent: AgentConfig;
    editingIndex: number | null;
  }>();

  let modeType = $state<"Solo" | "Dual">("Solo");
  let mainModelId = $state("");
  let groundModelId = $state("");
  let chatMode = $state<"ChatOnly" | "ProactiveInput">("ChatOnly");

  $effect(() => {
    if (showModal) {
      if ("Solo" in agent.model_exec_mode) {
        modeType = "Solo";
        mainModelId = agent.model_exec_mode.Solo.main_model;
        groundModelId = "";
      } else {
        modeType = "Dual";
        mainModelId = agent.model_exec_mode.Dual.main_model;
        groundModelId = agent.model_exec_mode.Dual.ground_model;
      }
      chatMode = agent.chat_mode;
    }
  });

  function save() {
    if (!agent.name.trim()) {
      toast.error("Agent 名称不能为空");
      return;
    }

    let newExecMode: AgentModelExecuteMode;
    if (modeType === "Solo") {
      if (!mainModelId) {
        toast.error("请选择主模型");
        return;
      }
      newExecMode = { Solo: { main_model: mainModelId } };
    } else {
      if (!mainModelId || !groundModelId) {
        toast.error("请选择主模型和辅助模型");
        return;
      }
      newExecMode = {
        Dual: { main_model: mainModelId, ground_model: groundModelId },
      };
    }

    const newAgent = {
      ...agent,
      model_exec_mode: newExecMode,
      chat_mode: chatMode,
    };

    if (editingIndex === null) {
      settingsStore.addAgent(newAgent);
    } else {
      settingsStore.updateAgent(editingIndex, newAgent);
    }
    settingsStore.save();
    showModal = false;
  }

  function cancel() {
    showModal = false;
  }
</script>

<Modal bind:showModal>
  {#snippet header()}
    <h1 class="mb-2 mt-2">{editingIndex === null ? "添加 Agent" : "编辑 Agent"}</h1>
  {/snippet}

  {#snippet children()}
    <div class="flex flex-col gap-[10px] p-5 overflow-y-auto">
      <div class="grid grid-cols-[max-content_1fr] gap-[10px] items-center">
        <label for="agent-name">名称</label>
        <input
          id="agent-name"
          type="text"
          bind:value={agent.name}
          class="p-[10px] border border-my-border-200 rounded"
          placeholder="Agent 名称"
        />

        <label for="model-exec-mode">模型执行模式</label>
        <div class="tabs tabs-box tabs-sm">
          <input
            type="radio"
            name="model-exec-mode"
            value="Solo"
            bind:group={modeType}
            class="tab"
            aria-label="Solo"
          />
          <input
            type="radio"
            name="model-exec-mode"
            value="Dual"
            bind:group={modeType}
            class="tab"
            aria-label="Dual"
          />
        </div>

        <label for="main-model">主模型</label>
        <select
          id="main-model"
          bind:value={mainModelId}
          class="p-[10px] border border-my-border-200 rounded"
        >
          <option value="" disabled>选择模型</option>
          {#each settingsStore.config.models as model}
            <option value={model.id}>{model.name} ({model.model_type})</option>
          {/each}
        </select>

        {#if modeType === "Dual"}
          <label for="ground-model">辅助模型</label>
          <select
            id="ground-model"
            bind:value={groundModelId}
            class="p-[10px] border border-my-border-200 rounded"
          >
            <option value="" disabled>选择模型</option>
            {#each settingsStore.config.models as model}
              <option value={model.id}>{model.name} ({model.model_type})</option>
            {/each}
          </select>
        {/if}

        <label for="chat-mode">聊天模式</label>
        <div class="flex items-center gap-2">
          <div class="tabs tabs-box tabs-sm">
            <input
              type="radio"
              name="chat-mode"
              value="ChatOnly"
              bind:group={chatMode}
              class="tab"
              aria-label="仅聊天"
            />
            <input
              type="radio"
              name="chat-mode"
              value="ProactiveInput"
              bind:group={chatMode}
              class="tab"
              aria-label="主动输入"
            />
          </div>
          <button
            class="btn btn-ghost btn-sm btn-circle"
            use:tooltip={{
              content: `"仅聊天": 不启用 CUA\n"主动输入": 主动向模型驱动 CUA 循环`,
              placement: "top-start",
              interactive: true,
              delay: 200,
            }}
            aria-label="聊天模式说明"
          >
            <RiInformationLine class="text-lg" />
          </button>
        </div>
      </div>

      <div class="flex flex-col gap-1">
        <label for="agent-desc">描述</label>
        <textarea
          id="agent-desc"
          bind:value={agent.description}
          use:autoResize
          class="p-[10px] border border-my-border-200 rounded min-h-[100px] overflow-hidden resize-none shrink-0"
          placeholder="Agent 描述"
        ></textarea>
      </div>

      <div class="flex justify-end gap-[10px] mt-2">
        {#if editingIndex === null}
          <button
            onclick={save}
            class="p-[10px] bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"
            ><RiAddLine class="text-lg" /> 添加 Agent</button
          >
        {:else}
          <button
            onclick={save}
            class="p-[10px] bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"
            ><RiEditLine class="text-lg" /> 更新 Agent</button
          >
        {/if}
        <button
          onclick={cancel}
          class="p-[10px] bg-neutral text-neutral-content border-none rounded cursor-pointer hover:bg-neutral-focus flex items-center gap-1"
          ><RiCloseLine class="text-lg" /> 取消</button
        >
      </div>
    </div>
  {/snippet}
</Modal>
