<script lang="ts">
  import { settingsStore } from "$lib/stores/settings.svelte";

  let proxyInput = $state("");

  // 当设置加载时，同步proxyInput
  $effect(() => {
    if (settingsStore.isLoaded) {
      proxyInput = settingsStore.config.proxy || "";
    }
  });

  function handleProxyChange() {
    settingsStore.setProxy(proxyInput.trim() || null);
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
      <span class="label-text-alt">留空表示不使用代理</span>
    </label>
  </div>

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