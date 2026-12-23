<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { ai, loadAi, loadKeyStatus, providerName, PROVIDERS, type ProviderConfig } from "#lib/ai.svelte.ts";

  // What the form shows. `ai.provider` is what is saved and in use.
  let draft = $state<ProviderConfig>({ ...ai.provider });
  let keyInput = $state("");
  let error = $state("");
  let notice = $state("");

  async function run(action: () => Promise<void>) {
    error = ""; notice = "";
    try { await action(); } catch (e) { error = String(e); }
  }

  const saveProvider = () => run(async () => {
    await invoke("save_ai_provider", { config: draft });
    keyInput = "";
    await loadAi();
    draft = { ...ai.provider };
    notice = `Using ${providerName()}.`;
  });

  const saveKey = () => run(async () => {
    await invoke("save_api_key", { key: keyInput });
    keyInput = "";
    await loadKeyStatus();
  });

  const clearKey = () => run(async () => {
    await invoke("clear_api_key");
    await loadKeyStatus();
  });

  onMount(() => run(async () => {
    await loadAi();
    draft = { ...ai.provider };
  }));
</script>

<h3>AI provider</h3>
<form onsubmit={(e) => { e.preventDefault(); saveProvider(); }}>
  <label>
    Provider
    <select bind:value={draft.kind} onchange={() => { draft.base_url = ""; draft.model = ""; }}>
      {#each Object.entries(PROVIDERS) as [kind, p]}<option value={kind}>{p.label}</option>{/each}
    </select>
  </label>
  {#if draft.kind !== "anthropic"}
    <label>
      Base URL
      <input placeholder={PROVIDERS[draft.kind].url} bind:value={draft.base_url} />
    </label>
    <label>
      Model
      <input placeholder="Name as the server lists it" bind:value={draft.model} />
    </label>
  {/if}
  <button type="submit">Use provider</button>
</form>

<h3>API key for {providerName()}</h3>
<p class="muted">
  {#if ai.keyStatus === "keyring"}A key is saved in the system keyring.
  {:else if ai.keyStatus === "environment"}Using environment credentials.
  {:else if ai.provider.kind === "anthropic"}Not configured.
  {:else}No key saved. Local servers don't need one.{/if}
</p>
<form onsubmit={(e) => { e.preventDefault(); saveKey(); }}>
  <input type="password" aria-label="API key" placeholder="API key (stored in the system keyring)" bind:value={keyInput} autocomplete="off" />
  <div class="row">
    <button type="submit" disabled={!keyInput.trim()}>Save key</button>
    {#if ai.keyStatus === "keyring"}<button type="button" onclick={clearKey}>Remove key</button>{/if}
  </div>
</form>

{#if error}<p class="error">{error}</p>{/if}
{#if notice}<p class="ok">{notice}</p>{/if}
<p class="muted">Resume and job text are sent to {providerName()} only when you click "Suggest changes".</p>

<style>
  h3 { font-size: .95rem; margin: 0 0 .5rem; }
  form { display: flex; flex-direction: column; gap: .6rem; margin-bottom: 1.5rem; }
  label { display: flex; flex-direction: column; gap: .25rem; font-size: .85rem; }
  input, select { padding: .5rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); }
  .row { display: flex; gap: .5rem; }
  button { align-self: flex-start; padding: .5rem 1rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  button:disabled { opacity: .5; cursor: default; }
  .muted { color: var(--muted); font-size: .85rem; }
  .error { color: var(--danger); }
  .ok { color: var(--add-fg); background: var(--add-bg); padding: .4rem .6rem; border-radius: 6px; }
</style>
