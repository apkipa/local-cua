<script lang="ts">
  import Modal from './Modal.svelte';
  import { invoke } from "@tauri-apps/api/core";
  import { RiBrainAi3Line, RiInformationLine, RiEditLine, RiDeleteBinLine, RiAddLine, RiSaveLine, RiCloseLine, RiArrowUpLine, RiArrowDownLine, RiFileCopyLine, RiAlertLine } from 'svelte-remixicon';
  import { toast } from 'svelte-sonner';
  import { flip } from 'svelte/animate';
  import { slide } from 'svelte/transition';
  import { quintOut } from 'svelte/easing';
  import { tick } from 'svelte';
  import { tooltip } from '../lib/actions/tooltip';

  interface ModelConfig {
    _ui_id?: string; // 新增：前端专用的唯一标识符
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
  let hasChanges = $state(false);
  let isLoaded = $state(false); // 控制初始动画
  let editingIndex: number | null = $state(null);
  let newModel: ModelConfig = $state({
    name: "",
    model_type: "Main",
    endpoint: "",
    api_key: "",
    system_prompt: "{{instruction}}",
  });
  let categories = $state([
    { key: 'models', label: '模型' },
    { key: 'about', label: '关于' }
  ]);
  let currentCategory = $state('models');
  let showEditModal = $state(false);

  async function loadConfig() {
    try {
      let rawConfig: AppPreferences = await invoke("get_config");
      // 为每个模型补充唯一 ID，用于动画追踪
      rawConfig.models = rawConfig.models.map(m => ({ ...m, _ui_id: crypto.randomUUID() }));
      config = rawConfig;

      hasChanges = false;

      // 等待 DOM 更新后再启用动画
      await tick();
      isLoaded = true;
    } catch (error) {
      console.error("Failed to load config:", error);
    }
  }

  async function saveConfig() {
    try {
      await invoke("save_config", { config });
      toast.success("配置已保存");
      hasChanges = false;
      showModal = false;
    } catch (error) {
      console.error("Failed to save config:", error);
      toast.error("保存失败");
    }
  }

  function addModel() {
    if (newModel.name.trim()) {
      config.models.push({ 
        ...newModel, 
        _ui_id: crypto.randomUUID() // 生成 ID
      });
      newModel = {
        name: "",
        model_type: "Main",
        endpoint: "",
        api_key: "",
        system_prompt: "",
      };
      showEditModal = false;
      hasChanges = true;
    } else {
      toast.error("模型名称不能为空");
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
      hasChanges = true;
    } else {
      toast.error("模型名称不能为空");
    }
  }

  function deleteModel(index: number) {
    config.models.splice(index, 1);
    config.models = [...config.models];
    hasChanges = true;
  }

  function copyModel(index: number) {
    const originalModel = config.models[index];
    const copiedModel: ModelConfig = {
      ...originalModel,
      name: `${originalModel.name} (copy)`,
      _ui_id: crypto.randomUUID()
    };
    config.models.splice(index + 1, 0, copiedModel);
    config.models = [...config.models];
    hasChanges = true;
  }

  function moveUp(index: number) {
    if (index > 0) {
      [config.models[index], config.models[index - 1]] = [config.models[index - 1], config.models[index]];
      config.models = [...config.models];
      hasChanges = true;
    }
  }

  function moveDown(index: number) {
    if (index < config.models.length - 1) {
      [config.models[index], config.models[index + 1]] = [config.models[index + 1], config.models[index]];
      config.models = [...config.models];
      hasChanges = true;
    }
  }

  function cancelEdit() {
    editingIndex = null;
    newModel = {
      name: "",
      model_type: "Main",
      endpoint: "",
      api_key: "",
      system_prompt: "{{instruction}}",
    };
    showEditModal = false;
  }

  function openAddModelModal() {
    editingIndex = null;
    newModel = {
      name: "",
      model_type: "Main",
      endpoint: "",
      api_key: "",
      system_prompt: "{{instruction}}",
    };
    showEditModal = true;
  }

  $effect(() => {
    if (showModal) {
      loadConfig();
    } else {
      isLoaded = false;
      config.models = [];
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
            <button onclick={openAddModelModal} class="px-3 py-1 bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"><RiAddLine class="text-lg" /> 添加模型</button>
          </div>

          <div class="flex flex-col gap-2.5">
            {#each config.models as model, index (model._ui_id)}
              <div 
                animate:flip={{ duration: 300, easing: quintOut }}
                in:slide={{ duration: isLoaded ? 200 : 0, axis: 'y' }}
                out:slide={{ duration: 200, axis: 'y' }}
                class="ml-2 mr-2 p-3.75 border border-my-border-300 rounded bg-base-100"
              >
                <h3 class="m-0 mb-[10px]">{model.name} <span class="inline-block bg-base-300 text-base-content px-2 py-1 rounded text-sm font-medium">{model.model_type}</span></h3>
                <p class="m-[5px_0]">端点: {model.endpoint}</p>
                <!-- <p class="m-[5px_0]">API密钥: {"*".repeat(model.api_key.length)}</p> -->
                <p class="m-[5px_0] flex items-center">
                  <span class="whitespace-nowrap shrink-0">系统提示词: </span>
                  <span class="truncate min-w-0 ml-1">{model.system_prompt}</span>
                </p>
                <div class="flex justify-end gap-2 mt-2">
                  <button onclick={() => moveUp(index)} disabled={index === 0} class="px-3 py-1 bg-info text-info-content border-none rounded cursor-pointer hover:bg-info-focus disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1"><RiArrowUpLine class="text-lg" /> 上移</button>
                  <button onclick={() => moveDown(index)} disabled={index === config.models.length - 1} class="px-3 py-1 bg-info text-info-content border-none rounded cursor-pointer hover:bg-info-focus disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1"><RiArrowDownLine class="text-lg" /> 下移</button>
                  <button onclick={() => copyModel(index)} class="px-3 py-1 bg-secondary text-secondary-content border-none rounded cursor-pointer hover:bg-secondary-focus flex items-center gap-1"><RiFileCopyLine class="text-lg" /> 复制</button>
                  <button onclick={() => { editModel(index); showEditModal = true; }} class="px-3 py-1 bg-warning text-base-content border-none rounded cursor-pointer hover:bg-warning-focus flex items-center gap-1"><RiEditLine class="text-lg" /> 编辑</button>
                  <button onclick={() => deleteModel(index)} class="px-3 py-1 bg-error text-error-content border-none rounded cursor-pointer hover:bg-error-focus flex items-center gap-1"><RiDeleteBinLine class="text-lg" /> 删除</button>
                </div>
              </div>
            {/each}
          </div>

          <div class="flex justify-end gap-[10px] mt-2 p-5 border-t border-my-border-300">
            <button onclick={saveConfig} disabled={!hasChanges} class="p-[10px_20px] border-none rounded cursor-pointer bg-primary text-primary-content hover:bg-primary-focus disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1"><RiSaveLine class="text-lg" /> 保存</button>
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
    <div class="flex flex-col gap-[10px] p-5 overflow-y-auto">
      <div class="grid grid-cols-[max-content_1fr] gap-[10px] items-center">
        <label for="model-name">模型名称</label>
        <input
          id="model-name"
          type="text"
          bind:value={newModel.name}
          class="p-[10px] border border-my-border-200 rounded"
        />
        <label for="model-type">模型类型</label>
        <select id="model-type" bind:value={newModel.model_type} class="p-[10px] border border-my-border-200 rounded">
          <option value="Main">Main</option>
          <option value="Ground">Ground</option>
        </select>
        <label for="endpoint">端点</label>
        <input
          id="endpoint"
          type="text"
          bind:value={newModel.endpoint}
          class="p-[10px] border border-my-border-200 rounded"
        />
        <label for="api-key">API 密钥</label>
        <input
          id="api-key"
          type="password"
          bind:value={newModel.api_key}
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
            placement: 'top-start',
            interactive: true,
            delay: 200
          }}
        >
          <RiInformationLine class="text-lg" />
        </button>
        {#if !newModel.system_prompt.includes("{{instruction}}")}
          <button 
            class="btn btn-ghost btn-sm btn-circle" 
            use:tooltip={{
              content: "系统提示词必须包含 {{instruction}} 变量",
              placement: 'top-start',
              interactive: false,
              delay: 200
            }}
          >
            <RiAlertLine class="text-warning text-lg" />
          </button>
        {/if}
      </div>
      <textarea
        id="system-prompt"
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

