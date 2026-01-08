<script lang="ts">
  import { settingsStore } from "$lib/stores/settings.svelte";
  import {
    RiAddLine,
    RiArrowDownSLine,
    RiArrowUpLine,
    RiArrowDownLine,
    RiFileCopyLine,
    RiEditLine,
    RiDeleteBinLine,
    RiSaveLine,
  } from "svelte-remixicon";
  import { flip } from "svelte/animate";
  import { slide } from "svelte/transition";
  import { quintOut } from "svelte/easing";
  import ModelEditModal from "./ModelEditModal.svelte";
  import {
    MODEL_TEMPLATES,
    DEFAULT_NEW_MODEL,
    EMPTY_NEW_MODEL,
  } from "$lib/constants";
  import type { ModelConfig } from "$lib/types";

  let showEditModal = $state(false);
  let editingIndex: number | null = $state(null);
  let newModel: ModelConfig = $state({ ...DEFAULT_NEW_MODEL });

  function generateUniqueName(baseName: string): string {
    const existingNames = settingsStore.config.models.map((m) => m.name);
    let name = baseName;
    let counter = 1;
    while (existingNames.includes(name)) {
      name = `${baseName} (${counter})`;
      counter++;
    }
    return name;
  }

  function openAddModelModal() {
    editingIndex = null;
    newModel = { ...DEFAULT_NEW_MODEL };
    showEditModal = true;
  }

  function editModel(index: number) {
    editingIndex = index;
    newModel = { ...settingsStore.config.models[index] };
    showEditModal = true;
  }

  function createFromTemplate(templateKey: string) {
    const template = MODEL_TEMPLATES[templateKey];
    if (template) {
      const uniqueName = generateUniqueName(template.name);
      newModel = { ...template, name: uniqueName, id: "" };
      editingIndex = null;
      showEditModal = true;
    }
  }
</script>

<div class="flex justify-between items-center pl-3 pr-2 pt-2 pb-2">
  <p class="text-lg font-semibold">
    共 {settingsStore.config.models.length} 个模型
  </p>
  <div class="flex gap-2">
    <button onclick={openAddModelModal} class="btn btn-success"
      ><RiAddLine class="text-lg" /> 添加模型</button
    >
    <div class="dropdown dropdown-end">
      <button tabindex="0" class="btn btn-outline"
        >从模板创建 <RiArrowDownSLine /></button
      >
      <ul
        class="dropdown-content menu bg-base-100 rounded-box z-[1] w-52 p-2 shadow"
      >
        <li>
          <button onclick={() => createFromTemplate("ui-tars-1.5-7b")}
            >ui-tars-1.5-7b</button
          >
        </li>
        <li>
          <button onclick={() => createFromTemplate("glm-4.6v-flash")}
            >glm-4.6v-flash</button
          >
        </li>
        <li>
          <button onclick={() => createFromTemplate("gemini-3-flash-preview")}
            >gemini-3-flash-preview</button
          >
        </li>
      </ul>
    </div>
  </div>
</div>

<div class="flex flex-col gap-2.5">
  {#each settingsStore.config.models as model, index (model.id)}
    <div
      animate:flip={{ duration: 300, easing: quintOut }}
      in:slide={{ duration: settingsStore.isLoaded ? 200 : 0, axis: "y" }}
      out:slide={{ duration: 200, axis: "y" }}
      class="ml-2 mr-2 p-3.75 border border-my-border-300 rounded bg-base-100"
    >
      <h3 class="m-0 mb-[10px]">
        {model.name}
        <span
          class="inline-block bg-base-300 text-base-content px-2 py-1 rounded text-sm font-medium"
          >{model.model_type}</span
        >
      </h3>
      <p class="m-[5px_0]">模型 ID: {model.model_id}</p>
      <!-- <p class="m-[5px_0]">端点: {model.endpoint}</p> -->
      <!-- <p class="m-[5px_0]">API密钥: {"*".repeat(model.api_key.length)}</p> -->
      <p class="m-[5px_0] flex items-center">
        <span class="whitespace-nowrap shrink-0">系统提示词: </span>
        <span class="truncate min-w-0 ml-1">{model.system_prompt}</span>
      </p>
      <div class="flex justify-end gap-2 mt-2">
        <button
          onclick={() => settingsStore.moveUp(index)}
          disabled={index === 0}
          class="px-3 py-1 bg-info text-info-content border-none rounded cursor-pointer hover:bg-info-focus disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1"
          ><RiArrowUpLine class="text-lg" /> 上移</button
        >
        <button
          onclick={() => settingsStore.moveDown(index)}
          disabled={index === settingsStore.config.models.length - 1}
          class="px-3 py-1 bg-info text-info-content border-none rounded cursor-pointer hover:bg-info-focus disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1"
          ><RiArrowDownLine class="text-lg" /> 下移</button
        >
        <button
          onclick={() => settingsStore.copyModel(index)}
          class="px-3 py-1 bg-secondary text-secondary-content border-none rounded cursor-pointer hover:bg-secondary-focus flex items-center gap-1"
          ><RiFileCopyLine class="text-lg" /> 复制</button
        >
        <button
          onclick={() => editModel(index)}
          class="px-3 py-1 bg-warning text-base-content border-none rounded cursor-pointer hover:bg-warning-focus flex items-center gap-1"
          ><RiEditLine class="text-lg" /> 编辑</button
        >
        <button
          onclick={() => settingsStore.deleteModel(index)}
          class="px-3 py-1 bg-error text-error-content border-none rounded cursor-pointer hover:bg-error-focus flex items-center gap-1"
          ><RiDeleteBinLine class="text-lg" /> 删除</button
        >
      </div>
    </div>
  {/each}
</div>

<div class="flex justify-end gap-[10px] mt-2 p-5 border-t border-my-border-300">
  <button
    onclick={() => settingsStore.save()}
    disabled={!settingsStore.hasChanges}
    class="p-[10px_20px] border-none rounded cursor-pointer bg-primary text-primary-content hover:bg-primary-focus disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1"
    ><RiSaveLine class="text-lg" /> 保存</button
  >
</div>

<ModelEditModal
  bind:showModal={showEditModal}
  bind:model={newModel}
  bind:editingIndex
/>
