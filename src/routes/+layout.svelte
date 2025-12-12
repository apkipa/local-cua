<script>
  let { children } = $props();
  import "../app.css";
  import { Toaster } from 'svelte-sonner';
</script>
{@render children()}

<Toaster richColors position="top-center" />
