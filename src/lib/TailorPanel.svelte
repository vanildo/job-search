<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { ai, loadAi, providerName } from "#lib/ai.svelte.ts";
  import { openSettings } from "#lib/settings/ui.svelte.ts";
  import { save as pickSavePath } from "@tauri-apps/plugin-dialog";
  import { formatDateTime } from "#lib/time.ts";

  type App = { id: number; company: string; position: string };
  type Resume = { id: number; name: string; is_base: boolean };
  type Score = { score: number; keyword_score: number; matched: string[]; missing: string[]; format_issues: string[] };
  type Change = { id: number; original: string; replacement: string; reason: string; warnings: string[] };
  type SuggestionSet = { baseline: Score; changes: Change[]; unsupported_keywords: string[] };
  type Preview = { text: string; score: Score; skipped: number[] };
  type Version = { id: number; application_id: number; ats_score: number; created_at: string };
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
  let elapsed = $state(0);

  const waited = $derived(elapsed < 60 ? `${elapsed}s` : `${Math.floor(elapsed / 60)}m ${elapsed % 60}s`);

  // Count the wait, so a slow model doesn't look like a frozen app.
  $effect(() => {
    if (!busy) return;
    const started = Date.now();
    elapsed = 0;
    const timer = setInterval(() => (elapsed = Math.floor((Date.now() - started) / 1000)), 1000);
    return () => clearInterval(timer);
  });

  let exportPath = $state("");
  let exportFormat = $state("docx");

  $effect(() => {
    if (resumeId === null && resumes.length) resumeId = (resumes.find((r) => r.is_base) ?? resumes[0]).id;
  });

  // A different resume or application invalidates the suggestions on screen.
  $effect(() => {
    resumeId; appId;
    set = null; preview = null; accepted = {}; notice = ""; error = "";
    loadVersions();
  });

  async function loadVersions() {
    if (appId === null) { versions = []; return; }
    try { versions = await invoke<Version[]>("list_versions", { applicationId: appId }); }
    catch (e) { error = String(e); }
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
      const n = s.changes.length;
      if (!error) notice = n ? `${n} suggested change${n === 1 ? "" : "s"} ready to review below.` : "Finished. No changes worth making for this job.";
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
    error = ""; notice = "";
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

  /** Pick a file and write the tailored text there, without saving a version first. */
  async function exportPreview(format: "docx" | "pdf") {
    if (!preview) return;
    const content = preview.text;
    const company = apps.find((a) => a.id === appId)?.company.replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-|-$/g, "");
    error = ""; notice = "";
    try {
      const path = await pickSavePath({
        defaultPath: `resume${company ? `-${company}` : ""}.${format}`,
        filters: [{ name: format === "docx" ? "Word document" : "PDF", extensions: [format] }],
      });
      if (!path) return;
      notice = `Exported to ${await invoke<string>("export_resume", { content, path, format })}`;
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

  onMount(() => { loadAi().catch((e) => (error = String(e))); });
</script>

<section class="panel">
  <h2>Tailor a resume with AI</h2>

  <p class="muted">
    Using {providerName()}{ai.provider.kind === "anthropic" ? "" : ` · ${ai.provider.model}`}{ai.provider.kind === "anthropic" && ai.keyStatus === "none" ? " (no credentials yet)" : ""}.
    <button class="link" onclick={() => openSettings("ai")}>AI settings</button>
  </p>

  {#if resumes.length === 0}
    <p class="muted">Import a resume first.</p>
  {:else}
    <div class="row">
      <select bind:value={resumeId} disabled={busy}>
        {#each resumes as r}<option value={r.id}>{r.name}{r.is_base ? " (base)" : ""}</option>{/each}
      </select>
      <select bind:value={appId} disabled={busy}>
        <option value={null}>Select application…</option>
        {#each apps as a}<option value={a.id}>{a.company} – {a.position}</option>{/each}
      </select>
      <button onclick={suggest} disabled={busy || appId === null}>{busy ? "Working…" : "Suggest changes"}</button>
    </div>
  {/if}

  <!-- Sticky, so messages from the buttons further down stay in view. -->
  <div class="status">
    {#if busy}
      <div class="working">
        <div role="status">Asking {providerName()} to tailor your resume…</div>
        <progress aria-label="Waiting for suggestions"></progress>
        <div class="muted">{waited} elapsed{ai.provider.kind === "anthropic" ? "" : ". Local models can take several minutes."}</div>
      </div>
    {/if}
    <div role="alert">{#if error}<p class="error">{error}</p>{/if}</div>
    <div role="status">{#if notice}<p class="ok">{notice}</p>{/if}</div>
  </div>

  {#if set}
    <p class="big">
      ATS score: {set.baseline.score}
      {#if preview}→ <strong>{preview.score.score}</strong>{/if}
      <small>(keywords {set.baseline.keyword_score}%{#if preview} → {preview.score.keyword_score}%{/if})</small>
    </p>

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
      <div class="row">
        <button onclick={saveVersion}>Save as version for this application</button>
        <button onclick={() => exportPreview("docx")}>Export as Word</button>
        <button onclick={() => exportPreview("pdf")}>Export as PDF</button>
      </div>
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
  .row { display: flex; gap: .5rem; margin: .5rem 0; }
  input, select { padding: .5rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); }
  input:not([type]) { flex: 1; }
  button { padding: .5rem 1rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  button:disabled { opacity: .5; cursor: default; }
  .link { background: none; color: var(--accent); padding: 0 .25rem; }
  .big { font-size: 1.2rem; }
  .muted { color: var(--muted); font-size: .85rem; }
  .status { position: sticky; top: .5rem; z-index: 1; }
  .working { padding: .5rem .6rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); }
  progress { width: 100%; accent-color: var(--accent); }
  .error, .ok { padding: .4rem .6rem; border-radius: 6px; margin: .5rem 0; }
  .error { color: var(--del-fg); background: var(--del-bg); }
  .ok { color: var(--add-fg); background: var(--add-bg); }
  .change { display: flex; gap: .6rem; align-items: flex-start; margin: .5rem 0; padding: .5rem; border: 1px solid var(--border); border-radius: 6px; }
  .del, .add { padding: .25rem .4rem; border-radius: 4px; margin-bottom: .25rem; white-space: pre-wrap; }
  .del { background: var(--del-bg); color: var(--del-fg); text-decoration: line-through; }
  .add { background: var(--add-bg); color: var(--add-fg); }
  .warn { background: var(--warn-bg); color: var(--warn-fg); padding: .25rem .4rem; border-radius: 4px; margin-top: .25rem; }
  pre { white-space: pre-wrap; background: var(--column); padding: .5rem; border-radius: 6px; }
</style>
