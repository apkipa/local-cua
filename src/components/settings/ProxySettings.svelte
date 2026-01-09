<script lang="ts">
  import { settingsStore } from "$lib/stores/settings.svelte";

  let proxyMode = $state<"off" | "manual" | "system">("off");
  let proxyInput = $state("");

  // 当设置加载时，同步proxyMode和proxyInput
  $effect(() => {
    if (settingsStore.isLoaded) {
      if (settingsStore.config.proxy) {
        proxyMode = settingsStore.config.proxy.mode;
        proxyInput = settingsStore.config.proxy.address || "";
      } else {
        proxyMode = "off";
        proxyInput = "";
      }
    }
  });

  function handleModeChange(mode: "off" | "manual" | "system") {
    proxyMode = mode;
    settingsStore.setProxyConfig({ mode, address: proxyInput || undefined });
  }

  function handleProxyChange() {
    if (proxyMode === "manual") {
      settingsStore.setProxyConfig({ mode: "manual", address: proxyInput });
    }
  }

  function saveProxy() {
    settingsStore.save();
  }
</script>

<div class="p-5">
  <h2 class="text-xl font-bold mb-4">代理设置</h2>
  <p class="text-sm text-gray-600 mb-4">
    设置HTTP代理服务器地址，用于网络请求。例如：http://127.0.0.1:7890 或 socks5://127.0.0.1:1080
  </p>

  <div class="form-control mb-4">
    <label class="label">
      <span class="label-text">代理模式</span>
    </label>
    <div class="flex gap-4">
      <label class="label cursor-pointer">
        <input
          type="radio"
          name="proxy-mode"
          value="off"
          checked={proxyMode === "off"}
          onchange={() => handleModeChange("off")}
          class="radio radio-primary"
        />
        <span class="label-text ml-2">关闭</span>
      </label>
      <label class="label cursor-pointer">
        <input
          type="radio"
          name="proxy-mode"
          value="manual"
          checked={proxyMode === "manual"}
          onchange={() => handleModeChange("manual")}
          class="radio radio-primary"
        />
        <span class="label-text ml-2">手动配置</span>
      </label>
      <label class="label cursor-pointer">
        <input
          type="radio"
          name="proxy-mode"
          value="system"
          checked={proxyMode === "system"}
          onchange={() => handleModeChange("system")}
          class="radio radio-primary"
        />
        <span class="label-text ml-2">系统代理</span>
      </label>
    </div>
  </div>

  {#if proxyMode === "manual"}
    <div class="form-control">
      <label class="label" for="proxy-input">
        <span class="label-text">代理地址</span>
      </label>
      <input
        id="proxy-input"
        type="text"
        placeholder="http://127.0.0.1:7890"
        class="input input-bordered"
        bind:value={proxyInput}
        oninput={handleProxyChange}
      />
      <label class="label">
        <span class="label-text-alt">请输入代理服务器地址</span>
      </label>
    </div>
  {/if}

  <div class="mt-4">
    <button
      class="btn btn-primary"
      onclick={saveProxy}
      disabled={!settingsStore.hasChanges}
    >
      保存
    </button>
  </div>
</div>