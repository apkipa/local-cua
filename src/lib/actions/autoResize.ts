export function autoResize(node: HTMLTextAreaElement) {
  const resize = () => {
    node.style.height = "auto";
    node.style.height = `${node.scrollHeight}px`;
  };

  node.addEventListener("input", resize);

  let previousWidth = node.clientWidth;

  const observer = new ResizeObserver((entries) => {
    for (const entry of entries) {
      const width = entry.contentRect.width;
      if (width !== previousWidth) {
        previousWidth = width;
        resize();
      }
    }
  });

  observer.observe(node);
  
  // Initial resize
  resize();

  return {
    update() {
      resize();
    },
    destroy() {
      node.removeEventListener("input", resize);
      observer.disconnect();
    },
  };
}
