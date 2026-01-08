<script lang="ts">
  import Modal from "../Modal.svelte";
  import {
    RiInformationLine,
    RiAddLine,
    RiEditLine,
    RiCloseLine,
    RiAlertLine,
  } from "svelte-remixicon";
  import { tooltip } from "$lib/actions/tooltip";
  import { autoResize } from "$lib/actions/autoResize";
  import type { ModelConfig } from "$lib/types";
  import { settingsStore } from "$lib/stores/settings.svelte";
  import { toast } from "svelte-sonner";

  let {
    showModal = $bindable(),
    model = $bindable(),
    editingIndex = $bindable(),
  } = $props<{
    showModal: boolean;
    model: ModelConfig;
    editingIndex: number | null;
  }>();

  function save() {
    if (model.name.trim()) {
      if (editingIndex === null) {
        settingsStore.addModel(model);
      } else {
        settingsStore.updateModel(editingIndex, model);
      }
      showModal = false;
    } else {
      toast.error("模型名称不能为空");
    }
  }

  function cancel() {
    showModal = false;
  }
</script>

<Modal bind:showModal>
  {#snippet header()}
    <h1 class="mb-2 mt-2">{editingIndex === null ? "添加模型" : "编辑模型"}</h1>
  {/snippet}

  {#snippet children()}
    <div class="flex flex-col gap-[10px] p-5 overflow-y-auto">
      <div class="grid grid-cols-[max-content_1fr] gap-[10px] items-center">
        <label for="model-name">模型名称</label>
        <input
          id="model-name"
          type="text"
          bind:value={model.name}
          class="p-[10px] border border-my-border-200 rounded"
        />
        <label for="model-id">模型 ID</label>
        <input
          id="model-id"
          type="text"
          bind:value={model.model_id}
          class="p-[10px] border border-my-border-200 rounded"
        />
        <label for="model-type">模型类型</label>
        <select
          id="model-type"
          bind:value={model.model_type}
          class="p-[10px] border border-my-border-200 rounded"
        >
          <option value="Main">Main</option>
          <option value="Ground">Ground</option>
        </select>
        <label for="endpoint">端点</label>
        <input
          id="endpoint"
          type="text"
          bind:value={model.endpoint}
          class="p-[10px] border border-my-border-200 rounded"
        />
        <label for="api-key">API 密钥</label>
        <input
          id="api-key"
          type="password"
          bind:value={model.api_key}
          class="p-[10px] border border-my-border-200 rounded"
        />
      </div>
      <div class="flex items-center gap-1">
        <label for="system-prompt">系统提示</label>
        <button
          class="btn btn-ghost btn-sm btn-circle"
          use:tooltip={{
            content: `Available variables for substitution:
{{language}} - Current language
{{instruction}} - User instruction`,
            placement: "top-start",
            interactive: true,
            delay: 200,
          }}
        >
          <RiInformationLine class="text-lg" />
        </button>
        {#if !model.system_prompt.includes("{{instruction}}")}
          <button
            class="btn btn-ghost btn-sm btn-circle"
            use:tooltip={{
              content: "系统提示词必须包含 {{instruction}} 变量",
              placement: "top-start",
              interactive: false,
              delay: 200,
            }}
          >
            <RiAlertLine class="text-warning text-lg" />
          </button>
        {/if}
      </div>
      <textarea
        id="system-prompt"
        bind:value={model.system_prompt}
        use:autoResize
        class="p-[10px] border border-my-border-200 rounded min-h-[100px] overflow-hidden resize-none shrink-0"
      ></textarea>
      <div class="flex justify-end gap-[10px]">
        {#if editingIndex === null}
          <button
            onclick={save}
            class="p-[10px] bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"
            ><RiAddLine class="text-lg" /> 添加模型</button
          >
        {:else}
          <button
            onclick={save}
            class="p-[10px] bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"
            ><RiEditLine class="text-lg" /> 更新模型</button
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
