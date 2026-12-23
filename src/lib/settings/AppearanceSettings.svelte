<script lang="ts">
  import { apply, MODES, readMode, type ThemeMode } from "#lib/theme.ts";

  const LABEL: Record<ThemeMode, string> = { system: "Auto (follow the system)", light: "Light", dark: "Dark" };

  let mode = $state<ThemeMode>(readMode());
</script>

<h3>Theme</h3>
{#each MODES as m}
  <label><input type="radio" name="theme" value={m} bind:group={mode} onchange={() => apply(mode)} /> {LABEL[m]}</label>
{/each}

<style>
  h3 { font-size: .95rem; margin: 0 0 .5rem; }
  label { display: flex; gap: .5rem; align-items: center; padding: .3rem 0; cursor: pointer; }
</style>
