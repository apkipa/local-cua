import { tick } from 'svelte';

export function focusTrap(node: HTMLElement) {
	// 所有可聚焦的元素选择器
	const selector = 'a[href], button, input, textarea, select, details, [tabindex]:not([tabindex="-1"])';

	let previousActiveElement: Element | null = null;

	function handleKeydown(e: KeyboardEvent) {
		if (e.key !== 'Tab') return;

		const focusable = Array.from(node.querySelectorAll(selector))
			.filter(el => !el.hasAttribute('disabled') && el.getAttribute('aria-hidden') !== 'true') as HTMLElement[];

		if (focusable.length === 0) return;

		const first = focusable[0];
		const last = focusable[focusable.length - 1];

		// Shift + Tab：如果在第一个元素，跳到最后一个
		if (e.shiftKey && document.activeElement === first) {
			last.focus();
			e.preventDefault();
		}
		// Tab：如果在最后一个元素，跳回第一个
		else if (!e.shiftKey && document.activeElement === last) {
			first.focus();
			e.preventDefault();
		}
	}

	// 初始化：将焦点移入 Dialog 内部
	// await tick() 确保 DOM 已经完全渲染
	async function init() {
		await tick();
		previousActiveElement = document.activeElement;
		const first = node.querySelector(selector) as HTMLElement | null;
		if (first) first.focus();
	}

	init();

	window.addEventListener('keydown', handleKeydown);

	return {
		destroy() {
			window.removeEventListener('keydown', handleKeydown);
			// 将焦点还给之前聚焦的元素
			if (previousActiveElement && previousActiveElement instanceof HTMLElement) {
				previousActiveElement.focus();
			}
		}
	};
}
