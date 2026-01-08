<script lang="ts">
	import RiCloseLine from 'svelte-remixicon/RiCloseLine.svelte';
	import { focusTrap } from '$lib/actions/focusTrap';
	let { showModal = $bindable(), header, children } = $props();

	let activeAnimation = $state('');

	$effect(() => {
		if (showModal) {
			activeAnimation = 'opening';
		} else {
			activeAnimation = '';
		}
	});
</script>

{#if showModal}
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions, a11y_no_static_element_interactions -->
<div
	class="my-modal-backdrop"
	role="button"
	tabindex="0"
	onmousedown={(e) => { if (e.target === e.currentTarget) { e.preventDefault(); } }}
	onclick={(e) => { if (e.target === e.currentTarget) { activeAnimation = 'bounce'; } }}
	onanimationend={() => activeAnimation = ''}
>
	<div class="modal-content w-[90%] max-h-[80vh] border-none rounded-lg p-0 shadow-lg bg-base-100 flex flex-col m-auto {activeAnimation}" role="dialog" tabindex="-1" use:focusTrap onkeydown={(e) => { if (e.key === 'Escape') { showModal = false; e.stopPropagation(); } }}>
		<div class="modal-header px-5 py-0 pr-4 border-b border-my-border-300 font-bold text-base flex justify-between items-center shrink-0">
			<span>{@render header?.()}</span>
			<button class="btn-close text-xl cursor-pointer flex items-center justify-center bg-none border-none" onclick={() => showModal = false} aria-label="关闭"><RiCloseLine /></button>
		</div>
		<div class="modal-body flex-1 overflow-hidden flex flex-col">
			{@render children?.()}
		</div>
	</div>
</div>
{/if}

<style>
	/* 遮罩层样式 */
	.my-modal-backdrop {
		position: fixed;
		top: 0;
		left: 0;
		width: 100vw;
		height: 100vh;
		background-color: rgba(0, 0, 0, 0.5);
		display: flex;
		align-items: center;
		justify-content: center;
		z-index: 1000;
		animation: fadeIn 0.15s ease-out;
	}

	/* 动画 */
	.opening {
		animation: zoom 0.2s cubic-bezier(0.34, 1.56, 0.64, 1);
	}
	.bounce {
		animation: bounce 0.2s cubic-bezier(0.25, 0.46, 0.45, 0.94);
	}
	@keyframes zoom {
		from {
			transform: scale(0.95);
		}
		to {
			transform: scale(1);
		}
	}
	@keyframes bounce {
		0% { transform: scale(1); }
		50% { transform: scale(1.02); }
		100% { transform: scale(1); }
	}
	@keyframes fadeIn {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}
</style>
