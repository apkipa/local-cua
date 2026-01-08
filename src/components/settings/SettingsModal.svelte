<script lang="ts">
  import Modal from "../Modal.svelte";
  import {
    RiBrainAi3Line,
    RiInformationLine,
    RiAiAgentLine,
    RiLinksLine,
  } from "svelte-remixicon";
  import { settingsStore } from "$lib/stores/settings.svelte";
  import ModelSettings from "./ModelSettings.svelte";
  import AboutSettings from "./AboutSettings.svelte";
  import AgentSettings from "./AgentSettings.svelte";
  import ProxySettings from "./ProxySettings.svelte";

  let { showModal = $bindable() } = $props();

  let categories = $state([
    { key: "agent", label: "Agent" },
    { key: "models", label: "模型" },
    { key: "proxy", label: "代理" },
    { key: "about", label: "关于" },
  ]);
  let currentCategory = $state("");

  // 处理模态框状态变化：打开时加载配置
  $effect(() => {
    if (showModal) {
      currentCategory = categories[0].key;
      settingsStore.load();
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
            <li class="mb-[5px]">
              <button
                class="w-full p-[10px] cursor-pointer border-none rounded bg-none text-left flex items-center gap-2 {currentCategory ===
                category.key
                  ? 'bg-primary text-primary-content hover:bg-primary-focus'
                  : 'hover:bg-base-200'}"
                onclick={() => (currentCategory = category.key)}
              >
                {#if category.key === "agent"}
                  <RiAiAgentLine class="text-lg" />
                {:else if category.key === "models"}
                  <RiBrainAi3Line class="text-lg" />
                {:else if category.key === "proxy"}
                  <RiLinksLine class="text-lg" />
                {:else if category.key === "about"}
                  <RiInformationLine class="text-lg" />
                {/if}
                {category.label}
              </button>
            </li>
          {/each}
        </ul>
      </div>
      <div class="flex-1 overflow-y-auto">
        {#if currentCategory === "agent"}
          <AgentSettings />
        {/if}
        {#if currentCategory === "models"}
          <ModelSettings />
        {/if}
        {#if currentCategory === "proxy"}
          <ProxySettings />
        {/if}
        {#if currentCategory === "about"}
          <AboutSettings />
        {/if}
      </div>
    </div>
  {/snippet}
</Modal>
