import type { Action } from 'svelte/action';

// Defines possible positions for the tooltip relative to the target element
export type TooltipPlacement =
  | 'top' | 'top-start' | 'top-end'
  | 'bottom' | 'bottom-start' | 'bottom-end'
  | 'left' | 'left-start' | 'left-end'
  | 'right' | 'right-start' | 'right-end';

// Configuration options for the tooltip
export interface TooltipOptions {
  content: string; // The text content to display in the tooltip
  placement?: TooltipPlacement; // Position of the tooltip (default: 'top')
  interactive?: boolean; // Whether the tooltip can be interacted with (default: false)
  delay?: number; // Delay in ms before hiding the tooltip after mouse leave (default: 100)
}

// Svelte action that adds tooltip functionality to an element
export const tooltip: Action<HTMLElement, string | TooltipOptions> = (node, params) => {
  let tooltipElem: HTMLDivElement | null = null; // The DOM element for the tooltip
  let text = ''; // Tooltip content text
  let placement: TooltipPlacement = 'top'; // Current placement setting
  let interactive = false; // Whether tooltip is interactive
  let delay = 100; // Delay before hiding in ms

  // Timer references for managing delayed hide and animations
  let removeTimer: number | undefined; // Timer for removing tooltip DOM element after animation
  let hideTimer: number | undefined; // Timer for triggering hide logic with delay

  // Parses the action parameters to set tooltip options
  const parseParams = (p: string | TooltipOptions) => {
    if (typeof p === 'string') {
      text = p;
    } else {
      text = p.content;
      placement = p.placement || 'top';
      interactive = p.interactive ?? false;
      delay = p.delay ?? 100;
    }
  };

  parseParams(params);

  // Calculates and sets the absolute position of the tooltip based on placement
  function updatePosition() {
    if (!tooltipElem) return;
    const rect = node.getBoundingClientRect();
    const tipRect = tooltipElem.getBoundingClientRect();

    let top = 0;
    let left = 0;
    const offset = 8; // Space between tooltip and element

    // Set base position based on main direction (top/bottom/left/right)
    switch (placement.split('-')[0]) {
      case 'top':
        top = rect.top - tipRect.height - offset;
        left = rect.left + (rect.width - tipRect.width) / 2;
        break;
      case 'bottom':
        top = rect.bottom + offset;
        left = rect.left + (rect.width - tipRect.width) / 2;
        break;
      case 'left':
        top = rect.top + (rect.height - tipRect.height) / 2;
        left = rect.left - tipRect.width - offset;
        break;
      case 'right':
        top = rect.top + (rect.height - tipRect.height) / 2;
        left = rect.right + offset;
        break;
    }

    // Adjust position for alignment (start/end) to align with element edges
    const alignment = placement.split('-')[1];
    if (alignment === 'start') {
      if (placement.startsWith('top') || placement.startsWith('bottom')) left = rect.left;
      else top = rect.top;
    } else if (alignment === 'end') {
      if (placement.startsWith('top') || placement.startsWith('bottom')) left = rect.right - tipRect.width;
      else top = rect.bottom - tipRect.height;
    }

    tooltipElem.style.top = `${top}px`;
    tooltipElem.style.left = `${left}px`;
  }

  // Handles window resize and scroll to update tooltip position
  const handleResize = () => {
    if (tooltipElem) updatePosition();
  };

  // Shows the tooltip
  function show() {
    if (!text) return; // Don't show if no content

    if (hideTimer) clearTimeout(hideTimer);

    // If removal is pending, cancel it and restore visibility
    if (removeTimer) {
      clearTimeout(removeTimer);
      removeTimer = undefined;
      if (tooltipElem) {
        tooltipElem.style.opacity = '1';
        return;
      }
    }

    if (tooltipElem) return; // Already visible

    // Create the tooltip DOM element
    tooltipElem = document.createElement('div');
    tooltipElem.textContent = text;

    const pointerEvents = interactive ? 'pointer-events-auto' : 'pointer-events-none';

    // CSS classes for styling: fixed position, high z-index, padding, colors, shadow, etc.
    tooltipElem.className = `
      fixed z-[9999] px-3 py-2 text-sm text-white bg-neutral rounded shadow-lg
      whitespace-pre-wrap max-w-xs transition-opacity duration-200 opacity-0
      ${pointerEvents}
    `;

    // Add event listeners for interactive tooltips
    if (interactive) {
      tooltipElem.addEventListener('mouseenter', () => {
        if (hideTimer) clearTimeout(hideTimer);
        if (removeTimer) clearTimeout(removeTimer);
        if (tooltipElem) tooltipElem.style.opacity = '1';
      });
      tooltipElem.addEventListener('mouseleave', scheduleHide);
    }

    document.body.appendChild(tooltipElem);
    updatePosition();

    // Trigger fade-in animation
    requestAnimationFrame(() => {
      if (tooltipElem) tooltipElem.style.opacity = '1';
    });
  }

  // Schedules the hide process with delay
  function scheduleHide() {
    hideTimer = window.setTimeout(startHideAnimation, delay);
  }

  // Starts the hide animation
  function startHideAnimation() {
    if (!tooltipElem) return;

    // Fade out
    tooltipElem.style.opacity = '0';

    // Remove from DOM after animation completes (200ms matches CSS duration)
    removeTimer = window.setTimeout(() => {
      if (tooltipElem) {
        tooltipElem.remove();
        tooltipElem = null;
      }
    }, 200);
  }

  // Immediately cleans up the tooltip
  function cleanup() {
    if (hideTimer) clearTimeout(hideTimer);
    if (removeTimer) clearTimeout(removeTimer);
    if (tooltipElem) {
      tooltipElem.remove();
      tooltipElem = null;
    }
  }

  // Event listeners for showing/hiding on mouse and focus events
  node.addEventListener('mouseenter', show);
  node.addEventListener('mouseleave', scheduleHide);
  node.addEventListener('focus', show);
  node.addEventListener('blur', scheduleHide);

  // Window event listeners for position updates on resize/scroll
  window.addEventListener('resize', handleResize);
  window.addEventListener('scroll', handleResize, { capture: true, passive: true });

  return {
    update(newParams) {
      parseParams(newParams);
      if (tooltipElem) {
        tooltipElem.textContent = text;
        updatePosition();
      }
    },
    destroy() {
      cleanup();
      // Remove all event listeners
      node.removeEventListener('mouseenter', show);
      node.removeEventListener('mouseleave', scheduleHide);
      node.removeEventListener('focus', show);
      node.removeEventListener('blur', scheduleHide);
      window.removeEventListener('resize', handleResize);
      window.removeEventListener('scroll', handleResize, { capture: true });
    }
  };
};
