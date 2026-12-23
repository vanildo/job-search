<script lang="ts">
  import "../app.css";
  import { onMount } from "svelte";
  import { followSystem } from "#lib/theme.ts";
  let { children } = $props();
  onMount(followSystem);
</script>

{@render children()}
