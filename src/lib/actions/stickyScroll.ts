import { type Writable } from 'svelte/store';
import type { StickyScrollApi } from '$lib/types';

/**
 * Svelte Action: 粘性滚动 (Sticky Scroll)
 * 当容器内容增加时，如果用户原本就在底部，则自动滚动到底部。
 *
 * @param {HTMLElement} node - 滚动的容器元素
 * @param {Object} options - 配置项
 * @param {boolean} [options.enabled=true] - 是否启用自动滚动
 * @param {number} [options.threshold=50] - 判定为"底部"的像素阈值
 * @param {ScrollBehavior} [options.behavior='auto'] - 滚动动画行为 ('auto' | 'smooth')
 * @param {Writable<StickyScrollApi | null>} [options.api] - Store 用于暴露 API 方法
 */
interface StickyParams {
	enabled?: boolean;
	threshold?: number;
	behavior?: ScrollBehavior;
	api?: Writable<StickyScrollApi | null>;
}

export function stickyScroll(
	node: HTMLElement,
	{ enabled = true, threshold = 50, behavior = 'auto', api }: StickyParams = {}
) {
	let isStickied = true; // 默认初始状态认为是粘在底部的
	let observer: MutationObserver;
	let resizeObserver: ResizeObserver;

	// 1. 检查当前是否在底部
	const checkStickiness = () => {
		// 容错处理：如果不可见或高度为0，不更新状态
		if (node.scrollHeight <= node.clientHeight) {
			isStickied = true;
			return;
		}

		const distFromBottom = node.scrollHeight - node.scrollTop - node.clientHeight;
		// 只要距离底部在阈值内，就认为是"粘住"的
		isStickied = distFromBottom <= threshold;
	};

	// 2. 执行滚动
	const scrollToBottom = (scrollBehavior: ScrollBehavior = behavior) => {
		if (isStickied && enabled) {
			node.scroll({
				top: node.scrollHeight,
				behavior: scrollBehavior
			});
		}
	};

	// 3. 定义 API 方法
	const reset = () => {
		console.log("Action: Resetting sticky state");
		isStickied = true;
		node.scrollTop = node.scrollHeight;
	};

	const scrollToBottomMethod = () => {
		scrollToBottom();
	};

	// 4. 将 API 对象写入 Store
	if (api) {
		api.set({
			reset,
			scrollToBottom: scrollToBottomMethod
		});
	}

	// 5. 监听用户手动滚动
	// 必须监听，因为如果用户手动向上滚，我们需要把 isStickied 标记为 false
	node.addEventListener('scroll', checkStickiness);

	// 6. 监听 DOM 内容变化 (核心)
	// 使用 MutationObserver 监听子节点增删或文本变化
	observer = new MutationObserver((mutations) => {
		// 只有当变动真正影响了高度时才滚动（可选优化，这里简化为有变动即尝试滚动）
		scrollToBottom();
	});

	observer.observe(node, {
		childList: true, // 监听子元素增删
		subtree: true,   // 监听后代元素
		characterData: true, // 监听文本内容变化
	});

	// 7. 监听容器大小变化 (处理图片加载等导致的高度变化)
	resizeObserver = new ResizeObserver(() => {
		scrollToBottom('auto');
	});

	resizeObserver.observe(node);

	// 初始化检查一次
	checkStickiness();

	return {
		// 支持动态更新参数
		update(newOptions: StickyParams) {
			enabled = newOptions.enabled ?? true;
			threshold = newOptions.threshold ?? 50;
			behavior = newOptions.behavior ?? 'smooth';

			// 处理 API Store 变化
			if (newOptions.api && newOptions.api !== api) {
				// 清理旧 Store
				if (api) api.set(null);
				// 设置新 Store
				api = newOptions.api;
				api.set({
					reset,
					scrollToBottom: scrollToBottomMethod
				});
			}

			// 参数更新后，可能需要重新判断或滚动
			if (enabled) scrollToBottom();
		},
		destroy() {
			node.removeEventListener('scroll', checkStickiness);
			observer.disconnect();
			resizeObserver.disconnect();
			// 清理 Store
			if (api) api.set(null);
		}
	};
}