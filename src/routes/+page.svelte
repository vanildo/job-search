<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import SettingsMenu from "$lib/settings/SettingsMenu.svelte";
  import TailorPanel from "$lib/TailorPanel.svelte";

  const STATUSES = ["Saved", "Applied", "Screening", "Interview", "Offer", "Rejected", "Withdrawn", "Ghosted"];

  type App = {
    id: number; company: string; position: string; url: string | null;
    source: string; status: string; notes: string | null;
  };

  let apps = $state<App[]>([]);
  let error = $state("");
  let form = $state({ company: "", position: "", url: "", location: "", salary: "", job_description: "" });
  let importing = $state(false);
  let dragId: number | null = null;

  async function load() {
    try { apps = await invoke<App[]>("list_applications"); }
    catch (e) { error = String(e); }
  }

  async function importUrl() {
    if (!form.url.trim()) return;
    importing = true; error = "";
    try {
      const j = await invoke<{ company: string; position: string; location: string | null; salary: string | null; job_description: string | null }>(
        "import_job", { url: form.url.trim() });
      form.company = j.company || form.company;
      form.position = j.position || form.position;
      form.location = j.location ?? "";
      form.salary = j.salary ?? "";
      form.job_description = j.job_description ?? "";
    } catch (e) { error = String(e); }
    importing = false;
  }

  async function add(e: Event) {
    e.preventDefault();
    if (!form.company.trim() || !form.position.trim()) return;
    try {
      await invoke("add_application", {
        app: { company: form.company.trim(), position: form.position.trim(), url: form.url.trim() || null,
                source: form.job_description ? "import" : "manual",
                location: form.location || null, salary: form.salary || null,
                job_description: form.job_description || null },
      });
      form = { company: "", position: "", url: "", location: "", salary: "", job_description: "" };
      await load();
    } catch (e) { error = String(e); }
  }

  async function move(id: number, status: string) {
    try { await invoke("set_status", { id, status }); await load(); }
    catch (e) { error = String(e); }
  }

  async function remove(id: number) {
    try { await invoke("delete_application", { id }); await load(); }
    catch (e) { error = String(e); }
  }

  type Resume = { id: number; name: string; content_md: string; is_base: boolean };
  type Score = { score: number; keyword_score: number; matched: string[]; missing: string[]; format_issues: string[] };
  let resumes = $state<Resume[]>([]);
  let resumePath = $state("");
  let scoreAppId = $state<number | null>(null);
  let scoreResumeId = $state<number | null>(null);
  let result = $state<Score | null>(null);

  async function loadResumes() {
    try {
      resumes = await invoke<Resume[]>("list_resumes");
      if (scoreResumeId === null && resumes.length) scoreResumeId = resumes[0].id;
    } catch (e) { error = String(e); }
  }

  async function importResume() {
    if (!resumePath.trim()) return;
    try {
      await invoke("import_resume", { path: resumePath.trim() });
      resumePath = "";
      await loadResumes();
    } catch (e) { error = String(e); }
  }

  async function makeBase(id: number) {
    try { await invoke("set_base_resume", { id }); await loadResumes(); } catch (e) { error = String(e); }
  }

  async function removeResume(id: number) {
    try { await invoke("delete_resume", { id }); scoreResumeId = null; await loadResumes(); } catch (e) { error = String(e); }
  }

  async function runScore() {
    if (scoreResumeId === null || scoreAppId === null) return;
    error = ""; result = null;
    try {
      result = await invoke<Score>("score_resume", { resumeId: scoreResumeId, applicationId: scoreAppId });
    } catch (e) { error = String(e); }
  }

  onMount(() => { load(); loadResumes(); });
</script>

<main>
  <header>
    <h1>Job Tracker</h1>
    <SettingsMenu />
  </header>

  <form onsubmit={add}>
    <input placeholder="Company" bind:value={form.company} />
    <input placeholder="Position" bind:value={form.position} />
    <input placeholder="Link to opportunity" bind:value={form.url} />
    <button type="button" onclick={importUrl} disabled={importing || !form.url.trim()}>
      {importing ? "Importing…" : "Import from link"}
    </button>
    <button type="submit">Add</button>
  </form>

  {#if error}<p class="error">{error}</p>{/if}

  <div class="board">
    {#each STATUSES as status}
      <section role="list"
        ondragover={(e) => e.preventDefault()}
        ondrop={() => { if (dragId !== null) move(dragId, status); dragId = null; }}
      >
        <h2>{status} <span>{apps.filter((a) => a.status === status).length}</span></h2>
        {#each apps.filter((a) => a.status === status) as a (a.id)}
          <article draggable="true" ondragstart={() => (dragId = a.id)}>
            <strong>{a.position}</strong>
            <div>{a.company}</div>
            <footer>
              {#if a.url}<button class="link" onclick={() => openUrl(a.url!)}>Open</button>{/if}
              <button class="link" onclick={() => remove(a.id)}>Delete</button>
            </footer>
          </article>
        {/each}
      </section>
    {/each}
  </div>

  <section class="panel">
    <h2>Resumes &amp; ATS score</h2>
    <form onsubmit={(e) => { e.preventDefault(); importResume(); }}>
      <input placeholder="Path to resume (.pdf, .docx, .md, .txt)" bind:value={resumePath} />
      <button type="submit">Import resume</button>
    </form>
    <ul>
      {#each resumes as r (r.id)}
        <li>
          {r.name} {#if r.is_base}<em>(base)</em>{:else}<button class="link" onclick={() => makeBase(r.id)}>Make base</button>{/if}
          <button class="link" onclick={() => removeResume(r.id)}>Delete</button>
        </li>
      {/each}
    </ul>
    {#if resumes.length}
      <div class="row">
        <select bind:value={scoreResumeId}>
          {#each resumes as r}<option value={r.id}>{r.name}</option>{/each}
        </select>
        <select bind:value={scoreAppId}>
          <option value={null}>Select application…</option>
          {#each apps as a}<option value={a.id}>{a.company} – {a.position}</option>{/each}
        </select>
        <button onclick={runScore} disabled={scoreAppId === null}>Score</button>
      </div>
    {/if}
    {#if result}
      <p class="big">ATS score: {result.score}/100 <small>(keywords {result.keyword_score}%)</small></p>
      {#if result.missing.length}<p><strong>Missing:</strong> {result.missing.join(", ")}</p>{/if}
      {#if result.matched.length}<p><strong>Matched:</strong> {result.matched.join(", ")}</p>{/if}
      {#if result.format_issues.length}
        <p><strong>Format issues:</strong></p>
        <ul>{#each result.format_issues as i}<li>{i}</li>{/each}</ul>
      {/if}
    {/if}
  </section>

  <TailorPanel {apps} {resumes} />
</main>

<style>
  main { padding: 1rem; }
  header { display: flex; justify-content: space-between; align-items: center; margin-bottom: 1rem; }
  h1 { margin: 0; }
  form { display: flex; gap: .5rem; margin-bottom: 1rem; }
  input, select { padding: .5rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); }
  input { flex: 1; }
  input::placeholder { color: var(--muted); }
  button { padding: .5rem 1rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  button:disabled { opacity: .5; cursor: default; }
  .board { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(200px, 1fr); gap: .75rem; overflow-x: auto; }
  section { background: var(--column); border-radius: 8px; padding: .5rem; min-height: 60vh; }
  h2 { font-size: .9rem; margin: .25rem; display: flex; justify-content: space-between; }
  article { background: var(--surface); border-radius: 6px; padding: .6rem; margin-bottom: .5rem; cursor: grab; box-shadow: 0 1px 2px var(--shadow); }
  footer { margin-top: .4rem; display: flex; gap: .5rem; }
  .link { background: none; color: var(--accent); padding: 0; }
  .panel { margin-top: 1.5rem; min-height: 0; background: var(--surface); }
  .row { display: flex; gap: .5rem; margin: .5rem 0; }
  .big { font-size: 1.2rem; }
  .error { color: var(--danger); }
</style>
