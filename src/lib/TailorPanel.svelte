<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { save as pickSavePath } from "@tauri-apps/plugin-dialog";
  import { formatDateTime } from "#lib/time.ts";

  type App = { id: number; company: string; position: string };
  type Resume = { id: number; name: string; is_base: boolean };
  type Score = { score: number; keyword_score: number; matched: string[]; missing: string[]; format_issues: string[] };
  type Change = { id: number; original: string; replacement: string; reason: string; warnings: string[] };
  type SuggestionSet = { baseline: Score; changes: Change[]; unsupported_keywords: string[] };
  type Preview = { text: string; score: Score; skipped: number[] };
  type Version = { id: number; application_id: number; ats_score: number; created_at: string };
  type KeyStatus = "keyring" | "environment" | "none";

  let { apps, resumes }: { apps: App[]; resumes: Resume[] } = $props();

  let resumeId = $state<number | null>(null);
  let appId = $state<number | null>(null);
  let set = $state<SuggestionSet | null>(null);
  let accepted = $state<Record<number, boolean>>({});
  let preview = $state<Preview | null>(null);
  let versions = $state<Version[]>([]);
  let busy = $state(false);
  let error = $state("");
  let notice = $state("");

  let keyStatus = $state<KeyStatus>("none");
  let keyInput = $state("");
  let exportPath = $state("");
  let exportFormat = $state("docx");

  $effect(() => {
    if (resumeId === null && resumes.length) resumeId = (resumes.find((r) => r.is_base) ?? resumes[0]).id;
  });

  // A different resume or application invalidates the suggestions on screen.
  $effect(() => {
    resumeId; appId;
    set = null; preview = null; accepted = {}; notice = "";
    loadVersions();
  });

  async function loadKeyStatus() {
    keyStatus = await invoke<KeyStatus>("api_key_status");
  }

  async function loadVersions() {
    if (appId === null) { versions = []; return; }
    try { versions = await invoke<Version[]>("list_versions", { applicationId: appId }); }
    catch (e) { error = String(e); }
  }

  async function saveKey() {
    error = "";
    try { await invoke("save_api_key", { key: keyInput }); keyInput = ""; await loadKeyStatus(); }
    catch (e) { error = String(e); }
  }

  async function clearKey() {
    try { await invoke("clear_api_key"); await loadKeyStatus(); } catch (e) { error = String(e); }
  }

  async function suggest() {
    if (resumeId === null || appId === null) return;
    busy = true; error = ""; notice = ""; set = null; preview = null;
    try {
      const s = await invoke<SuggestionSet>("suggest_changes", { resumeId, applicationId: appId });
      set = s;
      // Edits with warnings start unticked so nothing questionable is accepted by default.
      accepted = Object.fromEntries(s.changes.map((c) => [c.id, c.warnings.length === 0]));
      await refresh();
    } catch (e) { error = String(e); }
    busy = false;
  }

  async function refresh() {
    if (!set || resumeId === null || appId === null) return;
    const chosen = set.changes.filter((c) => accepted[c.id]);
    try {
      preview = await invoke<Preview>("preview_changes", {
        resumeId, applicationId: appId,
        accepted: chosen.map(({ original, replacement, reason }) => ({ original, replacement, reason })),
      });
    } catch (e) { error = String(e); }
  }

  async function saveVersion() {
    if (!preview || resumeId === null || appId === null) return;
    try {
      const v = await invoke<Version>("save_version", { resumeId, applicationId: appId, content: preview.text });
      notice = `Saved version with ATS score ${v.ats_score}.`;
      await loadVersions();
    } catch (e) { error = String(e); }
  }

  async function exportVersion(id: number) {
    error = ""; notice = "";
    try {
      const written = await invoke<string>("export_version", { versionId: id, path: exportPath, format: exportFormat });
      notice = `Exported to ${written}`;
    } catch (e) { error = String(e); }
  }

  async function chooseExportPath() {
    try {
      const picked = await pickSavePath({
        defaultPath: `resume.${exportFormat}`,
        filters: [{ name: exportFormat.toUpperCase(), extensions: [exportFormat] }],
      });
      if (picked) exportPath = picked;
    } catch (e) { error = String(e); }
  }

  onMount(loadKeyStatus);
</script>

<section class="panel">
  <h2>Tailor a resume with Claude</h2>

  <details>
    <summary>
      Claude access:
      {keyStatus === "keyring" ? "key saved in the system keyring" : keyStatus === "environment" ? "using environment credentials" : "not configured"}
    </summary>
    <form onsubmit={(e) => { e.preventDefault(); saveKey(); }}>
      <input type="password" placeholder="Anthropic API key (stored in the system keyring)" bind:value={keyInput} autocomplete="off" />
      <button type="submit" disabled={!keyInput.trim()}>Save key</button>
      {#if keyStatus === "keyring"}<button type="button" onclick={clearKey}>Remove key</button>{/if}
    </form>
    <p class="muted">Resume and job text are sent to Claude only when you click "Suggest changes".</p>
  </details>

  {#if resumes.length === 0}
    <p class="muted">Import a resume first.</p>
  {:else}
    <div class="row">
      <select bind:value={resumeId}>
        {#each resumes as r}<option value={r.id}>{r.name}{r.is_base ? " (base)" : ""}</option>{/each}
      </select>
      <select bind:value={appId}>
        <option value={null}>Select application…</option>
        {#each apps as a}<option value={a.id}>{a.company} – {a.position}</option>{/each}
      </select>
      <button onclick={suggest} disabled={busy || appId === null}>{busy ? "Asking Claude…" : "Suggest changes"}</button>
    </div>
  {/if}

  {#if error}<p class="error">{error}</p>{/if}
  {#if notice}<p class="ok">{notice}</p>{/if}

  {#if set}
    <p class="big">
      ATS score: {set.baseline.score}
      {#if preview}→ <strong>{preview.score.score}</strong>{/if}
      <small>(keywords {set.baseline.keyword_score}%{#if preview} → {preview.score.keyword_score}%{/if})</small>
    </p>

    {#if set.changes.length === 0}
      <p class="muted">Claude found nothing worth changing for this job.</p>
    {/if}

    {#each set.changes as c (c.id)}
      <label class="change">
        <input type="checkbox" bind:checked={accepted[c.id]} onchange={refresh} />
        <div>
          <div class="del">{c.original}</div>
          <div class="add">{c.replacement}</div>
          <div class="muted">{c.reason}</div>
          {#each c.warnings as w}<div class="warn">⚠ {w}</div>{/each}
        </div>
      </label>
    {/each}

    {#if preview && preview.skipped.length}
      <p class="warn">{preview.skipped.length} accepted edit(s) overlap another and were skipped.</p>
    {/if}

    {#if set.unsupported_keywords.length}
      <p><strong>Gaps your resume gives no evidence for:</strong> {set.unsupported_keywords.join(", ")}. Add them only if they are true.</p>
    {/if}

    {#if preview}
      <button onclick={saveVersion}>Save as version for this application</button>
      <details><summary>Preview resume text</summary><pre>{preview.text}</pre></details>
    {/if}
  {/if}

  {#if appId !== null && versions.length}
    <h3>Saved versions</h3>
    <div class="row">
      <input placeholder="Export path, e.g. ~/resume-acme" bind:value={exportPath} />
      <button type="button" onclick={chooseExportPath}>Browse…</button>
      <select bind:value={exportFormat}>
        <option value="docx">DOCX</option>
        <option value="pdf">PDF</option>
        <option value="md">Markdown</option>
      </select>
    </div>
    <ul>
      {#each versions as v (v.id)}
        <li>
          #{v.id} · ATS {v.ats_score} · <span title={v.created_at}>{formatDateTime(v.created_at)}</span>
          <button class="link" onclick={() => exportVersion(v.id)} disabled={!exportPath.trim()}>Export</button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .panel { margin-top: 1.5rem; padding: .75rem; border-radius: 8px; background: var(--surface); }
  h2 { font-size: .9rem; margin: .25rem; }
  h3 { font-size: .85rem; margin: 1rem 0 .25rem; }
  .row, form { display: flex; gap: .5rem; margin: .5rem 0; }
  input, select { padding: .5rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); }
  input[type="password"], input:not([type]) { flex: 1; }
  button { padding: .5rem 1rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  button:disabled { opacity: .5; cursor: default; }
  .link { background: none; color: var(--accent); padding: 0 .25rem; }
  .big { font-size: 1.2rem; }
  .muted { color: var(--muted); font-size: .85rem; }
  .error { color: var(--danger); }
  .ok { color: var(--add-fg); background: var(--add-bg); padding: .4rem .6rem; border-radius: 6px; }
  .change { display: flex; gap: .6rem; align-items: flex-start; margin: .5rem 0; padding: .5rem; border: 1px solid var(--border); border-radius: 6px; }
  .del, .add { padding: .25rem .4rem; border-radius: 4px; margin-bottom: .25rem; white-space: pre-wrap; }
  .del { background: var(--del-bg); color: var(--del-fg); text-decoration: line-through; }
  .add { background: var(--add-bg); color: var(--add-fg); }
  .warn { background: var(--warn-bg); color: var(--warn-fg); padding: .25rem .4rem; border-radius: 4px; margin-top: .25rem; }
  pre { white-space: pre-wrap; background: var(--column); padding: .5rem; border-radius: 6px; }
</style>
