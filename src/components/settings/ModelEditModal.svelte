<script lang="ts">
  import Modal from "../Modal.svelte";
  import {
    RiInformationLine,
    RiResetLeftLine,
    RiAddLine,
    RiEditLine,
    RiCloseLine,
    RiAlertLine,
  } from "svelte-remixicon";
  import { tooltip } from "$lib/actions/tooltip";
  import { autoResize } from "$lib/actions/autoResize";
  import type { ModelConfig } from "$lib/types";
  import { DEFAULT_NEW_MODEL } from "$lib/constants";
  import { settingsStore } from "$lib/stores/settings.svelte";
  import { toast } from "svelte-sonner";

  let {
    showModal = $bindable(),
    model = $bindable(),
    editingIndex = $bindable(),
  } = $props<{
    showModal: boolean;
    model: ModelConfig;
    editingIndex: number | null;
  }>();

  type PromptEditorTab = "system" | "headers" | "body";

  let activeTab = $state<PromptEditorTab>("system");
  let extraHeadersText = $state<string>("{}");
  let extraBodyText = $state<string>("{}");
  let extraHeadersError = $state<string | null>(null);
  let extraBodyError = $state<string | null>(null);
  let didInit = $state(false);

  function isJsonObject(value: unknown): value is Record<string, unknown> {
    return typeof value === "object" && value !== null && !Array.isArray(value);
  }

  function toPrettyJson(value: unknown): string {
    if (!isJsonObject(value)) return JSON.stringify({}, null, 2);
    return JSON.stringify(value, null, 2);
  }

  function validateExtraHeaders(text: string): {
    error: string | null;
    value: Record<string, string> | null;
  } {
    const raw = text.trim();
    if (!raw) {
      return { error: "请输入 JSON object，例如 {\"X-Foo\":\"bar\"}", value: null };
    }

    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      return { error: "JSON 解析失败", value: null };
    }

    if (!isJsonObject(parsed)) {
      return {
        error: "必须是 JSON object（不能是 array / number / string / null）",
        value: null,
      };
    }

    const obj = parsed as Record<string, unknown>;
    for (const [key, value] of Object.entries(obj)) {
      if (!key.trim()) {
        return { error: "额外请求头不能包含空 key", value: null };
      }
      if (typeof value !== "string") {
        return { error: `额外请求头的值必须是 string（key: ${key}）`, value: null };
      }
    }

    return {
      error: null,
      value: Object.keys(obj).length ? (obj as Record<string, string>) : null,
    };
  }

  function validateExtraBody(text: string): {
    error: string | null;
    value: Record<string, any> | null;
  } {
    const raw = text.trim();
    if (!raw) {
      return {
        error: "请输入 JSON object，例如 {\"reasoning\": {\"effort\":\"high\"}}",
        value: null,
      };
    }

    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      return { error: "JSON 解析失败", value: null };
    }

    if (!isJsonObject(parsed)) {
      return {
        error: "必须是 JSON object（不能是 array / number / string / null）",
        value: null,
      };
    }

    const obj = parsed as Record<string, any>;
    return { error: null, value: Object.keys(obj).length ? obj : null };
  }

  function restoreDefaults() {
    if (activeTab === "system") {
      model.system_prompt = DEFAULT_NEW_MODEL.system_prompt;
      return;
    }
    if (activeTab === "headers") {
      extraHeadersText = JSON.stringify({}, null, 2);
      return;
    }
    extraBodyText = JSON.stringify({}, null, 2);
  }

  $effect(() => {
    if (!showModal) {
      didInit = false;
      return;
    }
    if (didInit) return;
    didInit = true;

    activeTab = "system";
    extraHeadersText = toPrettyJson(model.extra_headers ?? {});
    extraBodyText = toPrettyJson(model.extra_body ?? {});
    extraHeadersError = validateExtraHeaders(extraHeadersText).error;
    extraBodyError = validateExtraBody(extraBodyText).error;
  });

  $effect(() => {
    if (!showModal) return;
    const result = validateExtraHeaders(extraHeadersText);
    extraHeadersError = result.error;
    if (!result.error) {
      model.extra_headers = result.value;
    }
  });

  $effect(() => {
    if (!showModal) return;
    const result = validateExtraBody(extraBodyText);
    extraBodyError = result.error;
    if (!result.error) {
      model.extra_body = result.value;
    }
  });

  function save() {
    const headersResult = validateExtraHeaders(extraHeadersText);
    extraHeadersError = headersResult.error;
    if (headersResult.error) {
      toast.error(`额外请求头：${headersResult.error}`);
      return;
    }

    const bodyResult = validateExtraBody(extraBodyText);
    extraBodyError = bodyResult.error;
    if (bodyResult.error) {
      toast.error(`额外消息体：${bodyResult.error}`);
      return;
    }

    model.extra_headers = headersResult.value;
    model.extra_body = bodyResult.value;

    if (model.name.trim()) {
      if (editingIndex === null) {
        settingsStore.addModel(model);
      } else {
        settingsStore.updateModel(editingIndex, model);
      }
      showModal = false;
    } else {
      toast.error("模型名称不能为空");
    }
  }

  function cancel() {
    showModal = false;
  }
</script>

<Modal bind:showModal>
  {#snippet header()}
    <h1 class="mb-2 mt-2">{editingIndex === null ? "添加模型" : "编辑模型"}</h1>
  {/snippet}

  {#snippet children()}
    <div class="flex flex-col gap-[10px] p-5 overflow-y-auto">
      <div class="grid grid-cols-[max-content_1fr] gap-[10px] items-center">
        <label for="model-name">模型名称</label>
        <input
          id="model-name"
          type="text"
          bind:value={model.name}
          class="p-[10px] border border-my-border-200 rounded"
        />
        <label for="model-id">模型 ID</label>
        <input
          id="model-id"
          type="text"
          bind:value={model.model_id}
          class="p-[10px] border border-my-border-200 rounded"
        />
        <label for="model-type">模型类型</label>
        <div class="tabs tabs-box tabs-sm">
          <input
            type="radio"
            name="model-type"
            value="Main"
            bind:group={model.model_type}
            class="tab"
            aria-label="Main"
          />
          <input
            type="radio"
            name="model-type"
            value="Ground"
            bind:group={model.model_type}
            class="tab"
            aria-label="Ground"
          />
        </div>
        <label for="endpoint">端点</label>
        <input
          id="endpoint"
          type="text"
          bind:value={model.endpoint}
          class="p-[10px] border border-my-border-200 rounded"
        />
        <label for="api-key">API 密钥</label>
        <input
          id="api-key"
          type="password"
          bind:value={model.api_key}
          class="p-[10px] border border-my-border-200 rounded"
        />
      </div>
      <div class="mb-4">
        <h3 class="text-lg mb-2">模型能力</h3>
        <div class="flex flex-wrap gap-4">
          <div class="flex items-center gap-2">
            <label for="stream" class="cursor-pointer">启用流式响应</label>
            <input
              id="stream"
              type="checkbox"
              bind:checked={model.capabilities.stream}
              class="toggle toggle-primary"
            />
          </div>
          <div class="flex items-center gap-2">
            <span class="whitespace-nowrap">保留推理：</span>
            <div class="tabs tabs-box tabs-sm">
              <input
                type="radio"
                name="preserve-reasoning"
                value="Never"
                bind:group={model.capabilities.preserve_reasoning}
                class="tab"
                aria-label="从不"
              />
              <input
                type="radio"
                name="preserve-reasoning"
                value="CurrentOnly"
                bind:group={model.capabilities.preserve_reasoning}
                class="tab"
                aria-label="仅当前轮次"
              />
              <input
                type="radio"
                name="preserve-reasoning"
                value="All"
                bind:group={model.capabilities.preserve_reasoning}
                class="tab"
                aria-label="全部"
              />
            </div>
          </div>
          <div class="flex items-center gap-2">
            <span class="whitespace-nowrap">请求压缩：</span>
            <div class="tabs tabs-box tabs-sm">
              <input
                type="radio"
                name="request-compression"
                value="off"
                bind:group={model.capabilities.request_compression}
                class="tab"
                aria-label="关"
              />
              <input
                type="radio"
                name="request-compression"
                value="gzip"
                bind:group={model.capabilities.request_compression}
                class="tab"
                aria-label="gzip"
              />
              <input
                type="radio"
                name="request-compression"
                value="zstd"
                bind:group={model.capabilities.request_compression}
                class="tab"
                aria-label="zstd"
              />
            </div>
          </div>
        </div>
      </div>
      <div class="flex items-center gap-2">
        <div class="tabs tabs-box tabs-sm">
          <input
            type="radio"
            name="model-prompt-editor"
            value="system"
            bind:group={activeTab}
            class="tab"
            aria-label="系统提示"
          />
          <input
            type="radio"
            name="model-prompt-editor"
            value="headers"
            bind:group={activeTab}
            class="tab"
            aria-label="额外请求头"
          />
          <input
            type="radio"
            name="model-prompt-editor"
            value="body"
            bind:group={activeTab}
            class="tab"
            aria-label="额外消息体"
          />
        </div>
        <div class="flex items-center gap-1">
          <button
            class="btn btn-ghost btn-sm btn-circle"
            onclick={restoreDefaults}
            use:tooltip={{
              content: "恢复默认值",
              placement: "top",
              interactive: false,
              delay: 150,
            }}
            aria-label="恢复默认值"
          >
            <RiResetLeftLine class="text-lg" />
          </button>

          {#if activeTab === "system"}
            <button
              class="btn btn-ghost btn-sm btn-circle"
              use:tooltip={{
                content: `Available variables for substitution:
{{language}} - Current language
{{instruction}} - User instruction`,
                placement: "top-start",
                interactive: true,
                delay: 200,
              }}
            >
              <RiInformationLine class="text-lg" />
            </button>
            {#if !model.system_prompt.includes("{{instruction}}")}
              <button
                class="btn btn-ghost btn-sm btn-circle"
                use:tooltip={{
                  content: "系统提示词建议包含 {{instruction}} 变量",
                  placement: "top-start",
                  interactive: false,
                  delay: 200,
                }}
              >
                <RiAlertLine class="text-warning text-lg" />
              </button>
            {/if}
          {:else if activeTab === "headers" && extraHeadersError}
            <button
              class="btn btn-ghost btn-sm btn-circle"
              use:tooltip={{
                content: extraHeadersError,
                placement: "top-start",
                interactive: false,
                delay: 200,
              }}
            >
              <RiAlertLine class="text-error text-lg" />
            </button>
          {:else if activeTab === "body" && extraBodyError}
            <button
              class="btn btn-ghost btn-sm btn-circle"
              use:tooltip={{
                content: extraBodyError,
                placement: "top-start",
                interactive: false,
                delay: 200,
              }}
            >
              <RiAlertLine class="text-error text-lg" />
            </button>
          {/if}
        </div>
      </div>

      {#if activeTab === "system"}
        <textarea
          id="system-prompt"
          bind:value={model.system_prompt}
          use:autoResize
          class="p-[10px] border border-my-border-200 rounded min-h-[120px] overflow-hidden resize-none shrink-0"
        ></textarea>
      {:else if activeTab === "headers"}
        <textarea
          bind:value={extraHeadersText}
          use:autoResize
          class="p-[10px] border border-my-border-200 rounded min-h-[120px] overflow-hidden resize-none shrink-0 font-mono text-sm"
          placeholder={"{\"X-My-Header\":\"value\"}"}
        ></textarea>
      {:else}
        <textarea
          bind:value={extraBodyText}
          use:autoResize
          class="p-[10px] border border-my-border-200 rounded min-h-[120px] overflow-hidden resize-none shrink-0 font-mono text-sm"
          placeholder={"{\"reasoning\": {\"effort\":\"high\"}}"}
        ></textarea>
      {/if}
      <div class="flex justify-end gap-[10px]">
        {#if editingIndex === null}
          <button
            onclick={save}
            class="p-[10px] bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"
            ><RiAddLine class="text-lg" /> 添加模型</button
          >
        {:else}
          <button
            onclick={save}
            class="p-[10px] bg-success text-success-content border-none rounded cursor-pointer hover:bg-success-focus flex items-center gap-1"
            ><RiEditLine class="text-lg" /> 更新模型</button
          >
        {/if}
        <button
          onclick={cancel}
          class="p-[10px] bg-neutral text-neutral-content border-none rounded cursor-pointer hover:bg-neutral-focus flex items-center gap-1"
          ><RiCloseLine class="text-lg" /> 取消</button
        >
      </div>
    </div>
  {/snippet}
</Modal>
