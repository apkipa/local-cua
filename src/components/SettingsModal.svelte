<script lang="ts">
  import Modal from './Modal.svelte';
  import { invoke } from "@tauri-apps/api/core";
  import { RiBrainAi3Line, RiInformationLine, RiEditLine, RiDeleteBinLine, RiAddLine, RiSaveLine, RiCloseLine } from 'svelte-remixicon';
  import { toast } from 'svelte-sonner';

  interface ModelConfig {
    name: string;
    model_type: "Main" | "Ground";
    endpoint: string;
    api_key: string;
    system_prompt: string;
  }

  interface AppPreferences {
    version: number;
    models: ModelConfig[];
  }

  let { showModal = $bindable() } = $props();

  let config: AppPreferences = $state({ version: 1, models: [] });
  let editingIndex: number | null = $state(null);
  let newModel: ModelConfig = $state({
    name: "",
    model_type: "Main",
    endpoint: "",
    api_key: "",
    system_prompt: "",
  });
  let categories = $state([
    { key: 'models', label: '模型' },
    { key: 'about', label: '关于' }
  ]);
  let currentCategory = $state('models');
  let showEditModal = $state(false);

  async function loadConfig() {
    try {
      config = await invoke("get_config");
    } catch (error) {
      console.error("Failed to load config:", error);
    }
  }

  async function saveConfig() {
    try {
      await invoke("save_config", { config });
      toast.success("配置已保存");
      showModal = false;
    } catch (error) {
      console.error("Failed to save config:", error);
      toast.error("保存失败");
    }
  }

  function addModel() {
    if (newModel.name.trim()) {
      config.models.push({ ...newModel });
      newModel = {
        name: "",
        model_type: "Main",
        endpoint: "",
        api_key: "",
        system_prompt: "",
      };
      showEditModal = false;
    }
  }

  function editModel(index: number) {
    editingIndex = index;
    newModel = { ...config.models[index] };
  }

  function updateModel() {
    if (editingIndex !== null && newModel.name.trim()) {
      config.models[editingIndex] = { ...newModel };
      editingIndex = null;
      newModel = {
        name: "",
        model_type: "Main",
        endpoint: "",
        api_key: "",
        system_prompt: "",
      };
      showEditModal = false;
    }
  }

  function deleteModel(index: number) {
    config.models.splice(index, 1);
    config.models = [...config.models];
  }

  function cancelEdit() {
    editingIndex = null;
    newModel = {
      name: "",
      model_type: "Main",
      endpoint: "",
      api_key: "",
      system_prompt: "",
    };
    showEditModal = false;
  }

  $effect(() => {
    if (showModal) {
      loadConfig();
    }
  });
</script>

<Modal bind:showModal>
  {#snippet header()}
    <h1 class="mb-2 mt-2">设置</h1>
  {/snippet}

  {#snippet children()}
    <div class="flex h-[100vh] min-h-0">
      <div class="w-[200px] border-r border-my-border-300 p-5 overflow-hidden">
        <ul class="list-none p-0 m-0">
          {#each categories as category}
            <li class="mb-[5px]"><button class="w-full p-[10px] cursor-pointer border-none rounded bg-none text-left flex items-center gap-2 {currentCategory === category.key ? 'bg-primary text-primary-content hover:bg-primary-focus' : 'hover:bg-base-200'}" onclick={() => currentCategory = category.key}>
              {#if category.key === 'models'}
                <RiBrainAi3Line class="text-lg" />
              {:else if category.key === 'about'}
                <RiInformationLine class="text-lg" />
              {/if}
              {category.label}
            </button></li>
          {/each}
        </ul>
      </div>
      <div class="flex-1 overflow-y-auto">
        {#if currentCategory === 'models'}
          <div class="flex justify-between items-center pl-3 pr-2 pt-2 pb-2">
            <p class="text-lg font-semibold">共 {config.models.length} 个模型</p>
            <button onclick={() => { editingIndex = null; newModel = { name: "", model_type: "Main", endpoint: "", api_key: "", system_prompt: "" }; showEditModal = true; }} class="px-3 py-1 bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"><RiAddLine class="text-lg" /> 添加模型</button>
          </div>

          <div class="flex flex-col gap-2.5">
            {#each config.models as model, index}
              <div class="ml-2 mr-2 p-3.75 border border-my-border-300 rounded">
                <h3 class="m-0 mb-[10px]">{model.name} <span class="inline-block bg-base-300 text-base-content px-2 py-1 rounded text-sm font-medium">{model.model_type}</span></h3>
                <p class="m-[5px_0]">端点: {model.endpoint}</p>
                <!-- <p class="m-[5px_0]">API密钥: {"*".repeat(model.api_key.length)}</p> -->
                <p class="m-[5px_0] flex items-center">
                  <span class="whitespace-nowrap shrink-0">系统提示词: </span>
                  <span class="truncate min-w-0 ml-1">{model.system_prompt}</span>
                </p>
                <div class="flex justify-end gap-2 mt-2">
                  <button onclick={() => { editModel(index); showEditModal = true; }} class="px-3 py-1 bg-warning text-base-content border-none rounded cursor-pointer hover:bg-warning-focus flex items-center gap-1"><RiEditLine class="text-lg" /> 编辑</button>
                  <button onclick={() => deleteModel(index)} class="px-3 py-1 bg-error text-error-content border-none rounded cursor-pointer hover:bg-error-focus flex items-center gap-1"><RiDeleteBinLine class="text-lg" /> 删除</button>
                </div>
              </div>
            {/each}
          </div>

          <div class="flex justify-end gap-[10px] mt-2 p-5 border-t border-my-border-300">
            <button onclick={saveConfig} class="p-[10px_20px] border-none rounded cursor-pointer bg-primary text-primary-content hover:bg-primary-focus flex items-center gap-1"><RiSaveLine class="text-lg" /> 保存</button>
          </div>
        {/if}
        {#if currentCategory === 'about'}
          <div class="p-5">
            <h2 class="text-xl font-bold mb-4">Local CUA</h2>
            <p>一个基于 Tauri 和 Svelte 的本地计算机使用代理应用。</p>
            <br/>
            <p class="mb-2"><strong>版本:</strong> 0.1.0</p>
            <p class="mb-2"><strong>许可证:</strong> MIT</p>
            <p class="mb-2"><strong>作者:</strong> apkipa</p>
          </div>
        {/if}
      </div>
    </div>
  {/snippet}
</Modal>

<Modal bind:showModal={showEditModal}>
  {#snippet header()}
    <h1 class="mb-2 mt-2">{editingIndex === null ? '添加模型' : '编辑模型'}</h1>
  {/snippet}

  {#snippet children()}
    <div class="flex flex-col gap-[10px] p-5">
      <input
        type="text"
        placeholder="模型名称"
        bind:value={newModel.name}
        class="p-[10px] border border-my-border-200 rounded"
      />
      <select bind:value={newModel.model_type} class="p-[10px] border border-my-border-200 rounded">
        <option value="Main">Main</option>
        <option value="Ground">Ground</option>
      </select>
      <input
        type="text"
        placeholder="端点"
        bind:value={newModel.endpoint}
        class="p-[10px] border border-my-border-200 rounded"
      />
      <input
        type="password"
        placeholder="API密钥"
        bind:value={newModel.api_key}
        class="p-[10px] border border-my-border-200 rounded"
      />
      <textarea
        placeholder="系统提示"
        bind:value={newModel.system_prompt}
        class="p-[10px] border border-my-border-200 rounded min-h-[100px]"
      ></textarea>
      <div class="flex justify-end gap-[10px]">
        {#if editingIndex === null}
          <button onclick={addModel} class="p-[10px] bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"><RiAddLine class="text-lg" /> 添加模型</button>
        {:else}
          <button onclick={updateModel} class="p-[10px] bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"><RiEditLine class="text-lg" /> 更新模型</button>
        {/if}
        <button onclick={cancelEdit} class="p-[10px] bg-neutral text-neutral-content border-none rounded cursor-pointer hover:bg-neutral-focus flex items-center gap-1"><RiCloseLine class="text-lg" /> 取消</button>
      </div>
    </div>
  {/snippet}
</Modal>

