<script lang="ts">
  import { settingsStore } from "$lib/stores/settings.svelte";
</script>

<div class="p-5">
  <h2 class="text-xl font-bold mb-4">Local CUA</h2>
  <p>一个基于 Tauri 和 Svelte 的本地计算机使用代理应用。</p>
  <br />
  <p class="mb-2"><strong>版本:</strong> 0.1.0</p>
  <p class="mb-2"><strong>许可证:</strong> MIT</p>
  <p class="mb-2"><strong>作者:</strong> apkipa</p>
  <div class="mt-4">
    <button onclick={() => settingsStore.reset()} class="btn btn-error">
      重置所有设置
    </button>
  </div>
</div>
