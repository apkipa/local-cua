# Tauri + SvelteKit + TypeScript

This template should help get you started developing with Tauri, SvelteKit and TypeScript in Vite.

## Recommended IDE Setup

[VS Code](https://code.visualstudio.com/) + [Svelte](https://marketplace.visualstudio.com/items?itemName=svelte.svelte-vscode) + [Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode) + [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer).

---

# local-cua

一个 Windows 平台下的 Computer Use Agent。只需指定模型 API 端点即可运行。

## 使用方式

需要在设置中指定两个模型 API 端点：

* Main Model: \[可选\] 负责主要的逻辑处理与高层决策。
  * 推荐使用 gpt-5 等支持视觉输入的高智力模型。可选择本地部署。

* Grounding Model: 负责将高级决策转化为计算机可理解的具体指令。
  * 目前必须使用 [UI-TARS-1.5-7B](https://huggingface.co/ByteDance-Seed/UI-TARS-1.5-7B)。可选择使用 LM Studio 本地部署。

设定模型后，开始对话前，需要设定要操作的目标窗口(暂不支持选择整块屏幕)。
