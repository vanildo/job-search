<script lang="ts">
  import AiSettings from "./AiSettings.svelte";
  import AppearanceSettings from "./AppearanceSettings.svelte";
  import DataSettings from "./DataSettings.svelte";
  import LinkedInSettings from "./LinkedInSettings.svelte";
  import { openSettings, settings, type Section } from "./ui.svelte.ts";

  const SECTIONS: { id: Section; label: string }[] = [
    { id: "appearance", label: "Appearance" },
    { id: "ai", label: "AI" },
    { id: "linkedin", label: "LinkedIn" },
    { id: "data", label: "Data" },
  ];

  let dialog: HTMLDialogElement;

  $effect(() => {
    if (settings.open && !dialog.open) dialog.showModal();
    else if (!settings.open && dialog.open) dialog.close();
  });
</script>

<button class="menu" onclick={() => openSettings()} title="Settings" aria-label="Settings" aria-haspopup="dialog">
  <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
    <path d="M4 6h16M4 12h16M4 18h16" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
  </svg>
</button>

<dialog bind:this={dialog} onclose={() => (settings.open = false)} aria-labelledby="settings-title">
  <!-- Mounted only while open, so each visit starts from what is saved. -->
  {#if settings.open}
    <div class="bar">
      <h2 id="settings-title">Settings</h2>
      <button class="close" onclick={() => (settings.open = false)} aria-label="Close settings">✕</button>
    </div>
    <div class="body">
      <nav aria-label="Settings sections">
        {#each SECTIONS as s}
          <button aria-current={settings.section === s.id ? "page" : undefined} onclick={() => (settings.section = s.id)}>{s.label}</button>
        {/each}
      </nav>
      <div class="content">
        {#if settings.section === "ai"}<AiSettings />
        {:else if settings.section === "linkedin"}<LinkedInSettings />
        {:else if settings.section === "data"}<DataSettings />
        {:else}<AppearanceSettings />{/if}
      </div>
    </div>
  {/if}
</dialog>

<style>
  .menu, .close { display: inline-flex; padding: .35rem .5rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); cursor: pointer; }
  dialog { width: min(760px, 92vw); height: min(600px, 85vh); padding: 0; border: 1px solid var(--border); border-radius: 10px; background: var(--surface); color: var(--fg); }
  dialog[open] { display: flex; flex-direction: column; }
  dialog::backdrop { background: rgb(0 0 0 / .45); }
  .bar { display: flex; justify-content: space-between; align-items: center; padding: .6rem 1rem; border-bottom: 1px solid var(--border); }
  h2 { font-size: 1.05rem; margin: 0; }
  .body { flex: 1; display: flex; min-height: 0; }
  nav { display: flex; flex-direction: column; gap: .25rem; width: 10rem; padding: .6rem; background: var(--column); }
  nav button { text-align: left; padding: .5rem .75rem; border: 0; border-radius: 6px; background: none; color: var(--fg); cursor: pointer; }
  nav button[aria-current="page"] { background: var(--accent); color: var(--accent-fg); }
  .content { flex: 1; overflow-y: auto; padding: 1rem; }
</style>
