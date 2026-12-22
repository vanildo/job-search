<script lang="ts">
  import { onMount } from "svelte";
  import { apply, nextMode, readMode, type ThemeMode } from "#lib/theme.ts";

  const LABEL: Record<ThemeMode, string> = { system: "Auto", light: "Light", dark: "Dark" };
  const ICON: Record<ThemeMode, string> = { system: "🖥️", light: "☀️", dark: "🌙" };

  let mode = $state<ThemeMode>("system");

  onMount(() => {
    mode = readMode();
    apply(mode);
    // Follow OS changes while in "system" mode.
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => { if (mode === "system") apply(mode); };
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  });

  function cycle() {
    mode = nextMode(mode);
    apply(mode);
  }
</script>

<button class="theme" onclick={cycle} title="Theme: {LABEL[mode]} (click to change)" aria-label="Theme: {LABEL[mode]}">
  <span aria-hidden="true">{ICON[mode]}</span> {LABEL[mode]}
</button>

<style>
  .theme {
    padding: .35rem .75rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--fg);
    cursor: pointer;
  }
</style>
