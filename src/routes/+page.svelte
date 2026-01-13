<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Channel } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { SvelteSet } from 'svelte/reactivity';
  import { writable } from 'svelte/store';
  import SettingsModal from '../components/settings/SettingsModal.svelte';
  import { themeManager } from '$lib/stores/theme.svelte';
  import { settingsStore } from '$lib/stores/settings.svelte';
  import { RiSunLine, RiMoonLine, RiComputerLine, RiChatAi4Line, RiChatDeleteLine, RiSendPlaneFill, RiScreenshot2Line, RiSettings4Line, RiStopCircleLine, RiLoader4Line, RiArrowDownSLine, RiArrowRightSLine, RiEditLine, RiResetLeftLine } from 'svelte-remixicon';
  import { toast } from 'svelte-sonner';
  import type { ChatAgentStatus, ChatMessage, LlmChatMessageContent, LlmChatMessageContentPart, AppMessageEvent, StickyScrollApi } from '$lib/types';
  import { tooltip } from '$lib/actions/tooltip';
  import { stickyScroll } from '$lib/actions/stickyScroll';

  /**
   * 将未知错误转换为 Error 对象
   * 如果已经是 Error，直接返回；否则尝试 JSON.stringify，如果失败则使用 String()
   * @param maybeError 可能为错误的未知值
   * @returns 转换后的 Error 对象
   */
  function toError(maybeError: unknown): Error {
    if (maybeError instanceof Error) return maybeError;
    
    try {
      return new Error(JSON.stringify(maybeError));
    } catch {
      // fallback 应对循环引用等极端情况
      return new Error(String(maybeError));
    }
  }

  /**
   * 执行异步操作并在出错时显示错误提示和日志
   * 通过传入函数而不是 Promise，确保所有错误（同步和异步）都被捕获
   * @param action 要执行的异步操作函数
   * @param errorTitle 错误标题，用于日志和提示
   * @returns 操作结果或 undefined（出错时）
   */
  async function withToast<T>(
    action: () => Promise<T>, // 改动在这里
    errorTitle: string
  ): Promise<T | undefined> {
    try {
      // 我们在 try 块内部“延迟”执行这个函数
      return await action(); 
    } catch (error) {
      // 无论是同步错误（代码写错了）还是异步错误（后端挂了）
      // 这里全都能抓到！
      const err = toError(error);
      console.error(errorTitle, err);
      toast.error(`${errorTitle}: ${err.message}`);
      return undefined;
    }
  }

  let messages: ChatMessage[] = $state([]);
  let chatTitle = $state("新建对话");
  let inputMessage = $state("");
  let showSettings = $state(false);
  let isClearConfirming = $state(false);
  let textareaRef = $state<HTMLTextAreaElement>();
  let captureActive = $state(false);
  let captureTitle = $state("");
  let agentStatus = $state<ChatAgentStatus>("Idle");
  let errorMessage = $state<string | null>(null);
  let isRetrying = $state(false);

  let isEditMode = $state(false);

  // Sticky scroll API store
  let scrollApi = writable<StickyScrollApi | null>(null);

  let activeAgentName = $derived(settingsStore.config.active_agent ? settingsStore.config.agents.find(a => a.id === settingsStore.config.active_agent)?.name : null);

  let expandedReasoning = $state(new SvelteSet<number>()); // 记录展开的思考过程消息
  let pendingAutoFoldAssistantMessages = $state<Set<number>>(new Set()); // 等待自动折叠的助手消息

  function toggleReasoning(messageIndex: number) {
    pendingAutoFoldAssistantMessages.delete(messageIndex); // 从待折叠列表中移除
    if (expandedReasoning.has(messageIndex)) {
      expandedReasoning.delete(messageIndex);
    } else {
      expandedReasoning.add(messageIndex);
    }
  }

  function applyDelta(content: LlmChatMessageContent, delta: LlmChatMessageContentPart) {
    if (delta.type === "text") {
      if (!delta.data) return;
      const last = content.parts.length > 0 ? content.parts[content.parts.length - 1] : null;
      if (last && last.type === "text") {
        last.data += delta.data;
      } else {
        content.parts.push({ type: "text", data: delta.data });
      }
      return;
    }

    content.parts.push(delta);
  }

  async function setupChannel() {
    const chatChannel = new Channel<AppMessageEvent>();
    chatChannel.onmessage = (data: AppMessageEvent) => {
      console.log("Received message:", data);

      if (data.type === "InitialChat") {
        messages = data.messages;
      } else if (data.type === "NewChat") {
        messages.push(data.message);
        if (data.message.role === "assistant" && data.message.reasoning_content.parts.length > 0) {
          const idx = messages.length - 1;
          pendingAutoFoldAssistantMessages.add(idx);
          expandedReasoning.add(idx);
        }
      } else if (data.type === "ChatMessageDelta") {
        const delta = data.delta;

        if (messages.length === 0 || messages[messages.length - 1].role !== "assistant") {
          messages.push({
            role: "assistant",
            content: { parts: [] },
            reasoning_content: { parts: [] }
          });
        }

        const idx = messages.length - 1;
        const lastMessage = messages[idx];
        const dst = delta.is_reasoning ? lastMessage.reasoning_content : lastMessage.content;
        applyDelta(dst, delta.delta);

        if (delta.is_reasoning) {
          pendingAutoFoldAssistantMessages.add(idx);
          expandedReasoning.add(idx);
        }

        // Trigger reactivity
        messages = [...messages];
      } else if (data.type === "ChatMessageAppendToLastUser") {
        // Append an extra content part (e.g. proactive screenshot) to the last user message.
        let idx = -1;
        for (let i = messages.length - 1; i >= 0; i--) {
          if (messages[i].role === "user") {
            idx = i;
            break;
          }
        }

        if (idx === -1) {
          messages.push({
            role: "user",
            content: { parts: [data.part] },
            reasoning_content: { parts: [] }
          });
        } else {
          applyDelta(messages[idx].content, data.part);
        }

        // Trigger reactivity
        messages = [...messages];
      } else if (data.type === "ClearChat") {
        messages = [];
        expandedReasoning = new SvelteSet<number>();
        pendingAutoFoldAssistantMessages = new Set<number>();
      } else if (data.type === "TruncateChatToMessageIndex") {
        const idx = data.index;
        if (idx < 0) {
          messages = [];
          expandedReasoning = new SvelteSet<number>();
          pendingAutoFoldAssistantMessages = new Set<number>();
        } else {
          const newLen = Math.min(messages.length, idx + 1);
          messages = messages.slice(0, newLen);

          const nextExpanded = new SvelteSet<number>();
          for (const i of expandedReasoning) {
            if (i < newLen) nextExpanded.add(i);
          }
          expandedReasoning = nextExpanded;

          const nextPending = new Set<number>();
          for (const i of pendingAutoFoldAssistantMessages) {
            if (i < newLen) nextPending.add(i);
          }
          pendingAutoFoldAssistantMessages = nextPending;
        }
      } else if (data.type === "CaptureTargetStatusChanged") {
        captureActive = data.is_active;
        captureTitle = data.title;
      } else if (data.type === "ChatAgentStatusUpdate") {
        agentStatus = data.status;
        errorMessage = data.error_message;
      }
    };
    await withToast(() => invoke("subscribe_to_chat", { onMessage: chatChannel }), "Failed to subscribe to chat");
  }

  async function retryChat() {
    if (!errorMessage) return;
    if (agentStatus !== "Idle") return;

    isRetrying = true;
    const result = await withToast(() => invoke("retry_chat"), "Failed to retry");
    isRetrying = false;
    return result;
  }

  async function sendMessage() {
    if (inputMessage.trim()) {
      // 在发送新消息前，折叠所有待自动折叠的推理内容
      pendingAutoFoldAssistantMessages.forEach(key => {
        expandedReasoning.delete(key);
      });
      pendingAutoFoldAssistantMessages.clear();
      
      const message: ChatMessage = {
        role: "user",
        content: { parts: [{ type: "text", data: inputMessage }] },
        reasoning_content: { parts: [] }
      };
      const result = await withToast(() => invoke("add_message", { message }), "Failed to send message");
      if (result !== undefined) {
        inputMessage = "";
        if (textareaRef) {
          textareaRef.style.height = 'auto';
        }
      }
    }
  }

  async function handleClearChat() {
    if (!isClearConfirming) {
      isClearConfirming = true;
      return;
    }
    const result = await withToast(() => invoke("clear_chat"), "Failed to clear chat");
    if (result !== undefined) {
      isClearConfirming = false;
      if (isEditMode) {
        isEditMode = false;
      }
      // Reset scroll position when clearing chat
      $scrollApi?.reset();
    } else {
      isClearConfirming = false;
    }
  }

  async function selectCaptureTarget() {
    await withToast(() => invoke("select_capture_target"), "Failed to select capture target");
  }

  async function stopChat() {
    await withToast(() => invoke("stop_chat"), "Failed to stop chat");
  }

  function openSettings() {
    showSettings = true;
  }

  function getMessageText(content: LlmChatMessageContent): string {
    return content.parts
      .flatMap(part => {
        if (part.type === "text") return [part.data];
        if (part.type === "tool_response") return [getMessageText(part.data.content)];
        return [];
      })
      .join("");
  }

  function isErrorContent(content: LlmChatMessageContent): boolean {
    const text = getMessageText(content);
    try {
      const obj = JSON.parse(text);
      return typeof obj === 'object' && obj !== null && 'error' in obj;
    } catch {
      return false;
    }
  }

  function cycleTheme() {
    const themes: ('light' | 'black' | 'system')[] = ['light', 'black', 'system'];
    const currentIndex = themes.indexOf(themeManager.current);
    const nextIndex = (currentIndex + 1) % themes.length;
    themeManager.set(themes[nextIndex]);
  }

  $effect(() => {
    if (!isEditMode) {
      isClearConfirming = false;
    }
  });

  $effect(() => {
    getCurrentWindow().setTitle(`${chatTitle} - local-cua`);
  });

  onMount(async () => {
    await settingsStore.load();
    setupChannel();
  });
</script>

<main class="h-screen flex flex-col bg-base-100 text-base-content relative">
  <header class="flex justify-between items-center p-[10px] border-b border-my-border-300">
    <div class="flex items-center gap-3">
      <h1 class="text-lg font-semibold text-base-content">{chatTitle}</h1>
    </div>
    <div class="flex">
      {#if activeAgentName}
        <span class="badge badge-primary mr-2 self-center">{activeAgentName}</span>
      {/if}
      <button
        onclick={() => isEditMode = !isEditMode}
        aria-pressed={isEditMode}
        class="flex items-center justify-center gap-2 p-[8px] border border-transparent rounded-lg {isEditMode ? 'bg-green-500 text-white' : 'bg-base-200'} cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-primary min-w-[6.5rem] shrink-0 whitespace-nowrap"
      >
        <RiEditLine size="18" />
        编辑聊天
      </button>
      <div
        class="overflow-visible transition-all duration-200 ease-out shrink-0 drop-shadow-[0_2px_2px_rgba(0,0,0,0.2)]"
        style="max-width: {isEditMode ? '6.5rem' : '0'}; margin-left: {isEditMode ? '10px' : '0'};"
        aria-hidden={!isEditMode}
      >
        <div class="overflow-hidden">
          <button
            onclick={handleClearChat}
            onblur={() => isClearConfirming = false}
            tabindex={isEditMode ? 0 : -1}
            class="grid w-full place-items-center p-[8px] border border-transparent rounded-lg cursor-pointer transition-all duration-200 ease-out whitespace-nowrap {isClearConfirming ? 'bg-red-500 text-white hover:bg-red-600' : 'bg-base-200 hover:border-primary'} {isEditMode ? 'opacity-100 translate-x-0' : 'opacity-0 translate-x-3 pointer-events-none'}"
          >
            <span class="col-start-1 row-start-1 flex items-center justify-center gap-2 transition-all duration-200 {isClearConfirming ? 'opacity-0 invisible scale-90' : 'opacity-100 scale-100'}">
              <RiChatDeleteLine size="18" />
              清除聊天
            </span>
            <span class="col-start-1 row-start-1 flex items-center justify-center transition-all duration-200 {isClearConfirming ? 'opacity-100 scale-100' : 'opacity-0 invisible scale-90'}">
              确定？
            </span>
          </button>
        </div>
      </div>
      <button onclick={selectCaptureTarget} class="flex items-center justify-center gap-2 p-[8px] border border-transparent rounded-lg {captureActive ? 'bg-green-500 text-white' : 'bg-base-200'} cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-primary" use:tooltip={{ content: captureActive ? captureTitle : '', placement: 'bottom-end' }}>
        <RiScreenshot2Line size="18" />
      </button>
      <button onclick={cycleTheme} class="p-[8px] border border-transparent rounded-lg bg-base-200 cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-primary">
        {#if themeManager.current === 'light'}
          <RiSunLine size="20" />
        {:else if themeManager.current === 'black'}
          <RiMoonLine size="20" />
        {:else}
          <RiComputerLine size="20" />
        {/if}
      </button>
      <button onclick={openSettings} class="p-[8px] border border-transparent rounded-lg bg-base-200 cursor-pointer transition-colors duration-250 shadow-[0_2px_2px_rgba(0,0,0,0.2)] ml-[10px] hover:border-primary">
        <RiSettings4Line size="20" />
      </button>
    </div>
  </header>
  <div class="flex-1 overflow-y-auto p-[10px] {messages.length === 0 ? '' : '[scrollbar-gutter:stable]'}" use:stickyScroll={{ api: scrollApi }}>
    {#if messages.length === 0}
      <div class="flex flex-col items-center justify-center h-full text-neutral-400">
        <RiChatAi4Line size="48" class="mb-4 text-neutral-400" />
        <p class="select-none">要让 local-cua 做些什么？</p>
      </div>
    {:else}
      {#each messages as message, messageIndex}
        {#if message.role === 'assistant'}
          {#if message.reasoning_content.parts.length > 0}
            {@const isExpanded = expandedReasoning.has(messageIndex)}
            <div class="mb-[10px] p-2 border border-neutral-300 rounded-lg bg-neutral-50 text-neutral-700">
              <button 
                onclick={() => toggleReasoning(messageIndex)}
                class="flex items-center gap-2 text-xs text-neutral-500 font-medium hover:text-neutral-700 transition-colors cursor-pointer w-full text-left"
              >
                {#if isExpanded}
                  <RiArrowDownSLine size="14" />
                {:else}
                  <RiArrowRightSLine size="14" />
                {/if}
                思考过程
              </button>
              {#if isExpanded}
                <div class="text-sm mt-2 pl-4 border-l-2 border-neutral-300">{getMessageText(message.reasoning_content)}</div>
              {/if}
            </div>
          {/if}

          {#each message.content.parts as part}
            {#if part.type === 'text'}
              <div class="mb-[10px] p-2">{part.data}</div>
            {:else if part.type === 'tool_call'}
              <div class="mb-[10px] p-3 border border-blue-300 rounded-lg bg-blue-50 text-blue-800">
                <div class="flex items-center gap-2">
                  <div class="text-sm font-medium shrink-0">🔧 工具调用: {part.data.tool_name}</div>
                  <div class="text-xs text-blue-600 bg-blue-100 px-2 py-1 rounded truncate max-w-full">ID: {part.data.call_id}</div>
                </div>
                <div class="text-sm mt-2 font-mono bg-white p-2 rounded border">
                  <pre class="whitespace-pre-wrap">{JSON.stringify(part.data.arguments, null, 2)}</pre>
                </div>
              </div>
            {:else if part.type === 'tool_response'}
              {@const isError = isErrorContent(part.data.content)}
              <div class="mb-[10px] p-3 border rounded-lg {isError ? 'border-red-300 bg-red-50 text-red-800' : 'border-green-300 bg-green-50 text-green-800'}">
                <div class="flex items-center gap-2">
                  <div class="text-sm font-medium shrink-0">{isError ? '❌ 工具错误' : '✅ 工具结果'}</div>
                  <div class="text-xs {isError ? 'text-red-600 bg-red-100' : 'text-green-600 bg-green-100'} px-2 py-1 rounded truncate max-w-full">ID: {part.data.call_id}</div>
                </div>
                <div class="text-sm mt-2 bg-white p-2 rounded border">
                  {getMessageText(part.data.content)}
                </div>
              </div>
            {:else if part.type === 'binary'}
              <div class="mb-[10px] p-3 border border-neutral-300 rounded-lg bg-neutral-50 text-neutral-700">
                <div class="text-sm">Binary: {part.data.mime_type}</div>
              </div>
            {/if}
          {/each}
        {:else if message.role === 'tool'}
          <!-- Tool Result -->
          {#each message.content.parts as part}
            {#if part.type === 'tool_response'}
              {@const isError = isErrorContent(part.data.content)}
              <div class="mb-[10px] p-3 border rounded-lg {isError ? 'border-red-300 bg-red-50 text-red-800' : 'border-green-300 bg-green-50 text-green-800'}">
                <div class="flex items-center gap-2">
                  <div class="text-sm font-medium shrink-0">{isError ? '❌ 工具错误' : '✅ 工具结果'}</div>
                  <div class="text-xs {isError ? 'text-red-600 bg-red-100' : 'text-green-600 bg-green-100'} px-2 py-1 rounded truncate max-w-full">ID: {part.data.call_id}</div>
                </div>
                <div class="text-sm mt-2 bg-white p-2 rounded border">
                  {getMessageText(part.data.content)}
                </div>
              </div>
            {/if}
          {/each}
        {:else}
          <div class="mb-[10px] p-[8px_12px] rounded-lg max-w-[70%] bg-primary text-primary-content self-end ml-auto">{getMessageText(message.content)}</div>
        {/if}
      {/each}
      {#if errorMessage}
        <div class="mb-[10px] p-[8px_12px] rounded-lg bg-red-100 text-red-800 border border-red-300">
          <strong>错误：</strong>{errorMessage}
        </div>

        <div class="mb-[10px] flex justify-end">
          <button
            class="btn btn-ghost btn-sm btn-square"
            onclick={retryChat}
            disabled={agentStatus !== "Idle" || isRetrying}
            use:tooltip={{ content: '重试', placement: 'top' }}
            aria-label="重试"
          >
            <RiResetLeftLine size="18" class={isRetrying ? 'animate-spin' : ''} />
          </button>
        </div>
      {/if}
    {/if}
  </div>
  {#if agentStatus !== "Idle"}
    <div class="absolute bottom-15 left-0 right-0 flex items-center px-[10px] py-[5px] text-sm text-neutral-500 border-t border-my-border-300 bg-base-100/80">
      {#if agentStatus === "Thinking"}
        <RiLoader4Line class="animate-spin mr-2" size="16" />正在思考...
      {:else if agentStatus === "Responding"}
        <RiLoader4Line class="animate-spin mr-2" size="16" />正在回复...
      {/if}
    </div>
  {/if}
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
    {#if agentStatus === "Idle"}
    <button disabled={!inputMessage.trim()} onclick={sendMessage} class="flex items-center justify-center h-[40px] border border-transparent rounded-lg bg-primary text-primary-content cursor-pointer transition-all duration-250 hover:bg-primary-focus disabled:opacity-50 disabled:cursor-not-allowed aspect-square"><RiSendPlaneFill size="20" /></button>
    {:else}
    <button onclick={stopChat} class="flex items-center justify-center h-[40px] border border-transparent rounded-lg bg-red-500 text-white cursor-pointer transition-all duration-250 hover:bg-red-600 aspect-square"><RiStopCircleLine size="20" /></button>
    {/if}
  </div>
</main>

<SettingsModal bind:showModal={showSettings} />

<style>
  :global(body) {
    margin: 0;
    padding: 0;
  }
</style>
