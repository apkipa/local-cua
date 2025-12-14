<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Channel } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import SettingsModal from '../components/SettingsModal.svelte';
  import { themeManager } from '../lib/stores/theme.svelte';
  import { RiSunLine, RiMoonLine, RiComputerLine, RiChatAi4Line, RiChatDeleteLine, RiSendPlaneFill, RiScreenshot2Line } from 'svelte-remixicon';

  interface ChatMessage {
    role: "user" | "assistant" | "system";
    content: string;
  }

  let messages: ChatMessage[] = $state([]);
  let chatTitle = $state("新建对话");
  let inputMessage = $state("");
  let showSettings = $state(false);
  let isClearConfirming = $state(false);
  let textareaRef = $state<HTMLTextAreaElement>();

  async function setupChannel() {
    const chatChannel = new Channel<any>();
    chatChannel.onmessage = (data) => {
      // console.log("Received message:", data);

      if (data.type === "InitialChat") {
        messages = data.messages;
      } else if (data.type === "NewChat") {
        messages.push(data.message);
      } else if (data.type === "ClearChat") {
        messages = [];
      }
    };
    await invoke("subscribe_to_chat", { onMessage: chatChannel });
  }

  async function sendMessage() {
    if (inputMessage.trim()) {
      const message = { role: "user", content: inputMessage };
      await invoke("add_message", { message });
      inputMessage = "";
      if (textareaRef) {
        textareaRef.style.height = 'auto';
      }
    }
  }

  async function handleClearChat() {
    if (!isClearConfirming) {
      isClearConfirming = true;
      return;
    }
    await invoke("clear_chat");
    isClearConfirming = false;
  }

  async function captureTarget() {
    await invoke("capture_target");
  }

  function openSettings() {
    showSettings = true;
  }

  function cycleTheme() {
    const themes: ('light' | 'black' | 'system')[] = ['light', 'black', 'system'];
    const currentIndex = themes.indexOf(themeManager.current);
    const nextIndex = (currentIndex + 1) % themes.length;
    themeManager.set(themes[nextIndex]);
  }

  onMount(setupChannel);

  $effect(() => {
    getCurrentWindow().setTitle(`${chatTitle} - local-cua`);
  });
</script>

<main class="h-screen flex flex-col bg-base-100 text-base-content">
  <header class="flex justify-between items-center p-[10px] border-b border-my-border-300">
    <div class="flex items-center gap-3">
      <h1 class="text-lg font-semibold text-base-content">{chatTitle}</h1>
    </div>
    <div class="flex">
      <button onclick={captureTarget} class="flex items-center justify-center gap-2 p-[8px_16px] border border-transparent rounded-lg bg-base-200 cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-primary">
        <RiScreenshot2Line size="18" />
        捕获目标
      </button>
      <button
        onclick={handleClearChat}
        onblur={() => isClearConfirming = false}
        class="grid place-items-center p-[8px_16px] border border-transparent rounded-lg cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] min-w-[6.5rem] {isClearConfirming ? 'bg-red-500 text-white hover:bg-red-600' : 'bg-base-200 hover:border-primary'}"
      >
        <span class="col-start-1 row-start-1 flex items-center justify-center gap-2 transition-all duration-200 {isClearConfirming ? 'opacity-0 invisible scale-90' : 'opacity-100 scale-100'}">
          <RiChatDeleteLine size="18" />
          清除聊天
        </span>
        <span class="col-start-1 row-start-1 flex items-center justify-center transition-all duration-200 {isClearConfirming ? 'opacity-100 scale-100' : 'opacity-0 invisible scale-90'}">
          确定？
        </span>
      </button>
      <button onclick={cycleTheme} class="p-[8px_16px] border border-transparent rounded-lg bg-base-200 cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-primary">
        {#if themeManager.current === 'light'}
          <RiSunLine size="20" />
        {:else if themeManager.current === 'black'}
          <RiMoonLine size="20" />
        {:else}
          <RiComputerLine size="20" />
        {/if}
      </button>
      <button onclick={openSettings} class="p-[8px_16px] border border-transparent rounded-lg bg-base-200 cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-primary">设置</button>
    </div>
  </header>
  <div class="flex-1 overflow-y-auto p-[10px] {messages.length === 0 ? '' : '[scrollbar-gutter:stable]'}">
    {#if messages.length === 0}
      <div class="flex flex-col items-center justify-center h-full text-neutral-400">
        <RiChatAi4Line size="48" class="mb-4 text-neutral-400" />
        <p class="select-none">要让 local-cua 做些什么？</p>
      </div>
    {:else}
      {#each messages as message}
        <div class="mb-[10px] p-[8px_12px] rounded-lg max-w-[70%] {message.role === 'user' ? 'bg-primary text-primary-content self-end ml-auto' : 'bg-base-300 text-base-content'}">{message.content}</div>
      {/each}
    {/if}
  </div>
  <div class="flex items-end p-[10px] border-t border-my-border-300">
    <div class="flex-1 mr-[10px] p-[4px_12px] border border-my-border-300 rounded-lg bg-base-200 min-h-[40px] max-h-[200px] overflow-hidden flex items-center">
      <textarea
        bind:this={textareaRef}
        bind:value={inputMessage}
        placeholder="输入消息..."
        onkeydown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            sendMessage();
          }
        }}
        oninput={() => {
          if (textareaRef) {
            textareaRef.style.height = 'auto';
            const newHeight = Math.min(textareaRef.scrollHeight, 200 - 8); // 200px max-h minus padding (4px top + 4px bottom)
            textareaRef.style.height = newHeight + 'px';
          }
        }}
        rows="1"
        class="w-full text-base resize-none overflow-y-auto bg-transparent border-none outline-none"
      ></textarea>
    </div>
    <button disabled={!inputMessage.trim()} onclick={sendMessage} class="flex items-center justify-center h-[40px] border border-transparent rounded-lg bg-primary text-primary-content cursor-pointer transition-all duration-250 hover:bg-primary-focus disabled:opacity-50 disabled:cursor-not-allowed aspect-square"><RiSendPlaneFill size="20" /></button>
  </div>
</main>

<SettingsModal bind:showModal={showSettings} />

<style>
  :global(body) {
    margin: 0;
    padding: 0;
  }
</style>
