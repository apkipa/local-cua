<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Channel } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import SettingsModal from '../components/SettingsModal.svelte';

  interface ChatMessage {
    role: "user" | "assistant" | "system";
    content: string;
  }

  let messages: ChatMessage[] = $state([]);
  let inputMessage = $state("");
  let showSettings = $state(false);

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
    }
  }

  async function clearChat() {
    await invoke("clear_chat");
  }

  function openSettings() {
    showSettings = true;
  }

  onMount(setupChannel);
</script>

<main class="h-screen flex flex-col bg-gray-100 text-gray-900">
  <header class="flex justify-end p-[10px] border-b border-gray-300">
    <button onclick={clearChat} class="p-[8px_16px] border border-transparent rounded-lg bg-white cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-blue-500">清除聊天</button>
    <button onclick={openSettings} class="p-[8px_16px] border border-transparent rounded-lg bg-white cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-blue-500">设置</button>
  </header>
  <div class="flex-1 overflow-y-auto p-[10px]">
    {#each messages as message}
      <div class="mb-[10px] p-[8px_12px] rounded-lg max-w-[70%] {message.role === 'user' ? 'bg-blue-500 text-white self-end ml-auto' : 'bg-gray-200 text-gray-900'}">{message.content}</div>
    {/each}
  </div>
  <div class="flex p-[10px] border-t border-gray-300">
    <input
      bind:value={inputMessage}
      placeholder="输入消息..."
      onkeydown={(e) => e.key === "Enter" && sendMessage()}
      class="flex-1 p-[8px_12px] border border-gray-300 rounded-lg mr-[10px] text-base"
    />
    <button onclick={sendMessage} class="p-[8px_16px] border border-transparent rounded-lg bg-blue-500 text-white cursor-pointer transition-colors duration-250 hover:bg-blue-600">发送</button>
  </div>
</main>

<SettingsModal bind:showModal={showSettings} />

<style>
  :global(body) {
    margin: 0;
    padding: 0;
  }

  @media (prefers-color-scheme: dark) {
    .chat-container {
      background-color: #2f2f2f;
      color: #f6f6f6;
    }

    .chat-header {
      border-bottom-color: #555;
    }

    .clear-btn,
    .settings-btn {
      background-color: #0f0f0f98;
      color: #f6f6f6;
    }

    .message.assistant {
      background-color: #555;
      color: #f6f6f6;
    }

    .chat-input {
      border-top-color: #555;
    }

    .chat-input input {
      background-color: #0f0f0f98;
      color: #f6f6f6;
      border-color: #555;
    }
  }
</style>
