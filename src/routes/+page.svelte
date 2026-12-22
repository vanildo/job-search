<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { open as pickFile } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import ThemeToggle from "#lib/ThemeToggle.svelte";
  import TailorPanel from "#lib/TailorPanel.svelte";
  import ApplicationModal from "#lib/ApplicationModal.svelte";
  import DashboardPanel from "#lib/DashboardPanel.svelte";
  import RemindersPanel from "#lib/RemindersPanel.svelte";
  import SettingsPanel from "#lib/SettingsPanel.svelte";
  import { STATUSES, type App } from "#lib/types.ts";
  import { formatDate, formatDateTime, formatRelative } from "#lib/time.ts";



  const TABS = ["Board", "Dashboard", "Resumes", "Settings"] as const;
  let tab = $state<(typeof TABS)[number]>("Board");
  // Bumped whenever data the dashboard or reminder list shows may have changed.
  let dataVersion = $state(0);
  const bump = () => dataVersion++;

  let apps = $state<App[]>([]);
  let selectedId = $state<number | null>(null);
  let selected = $derived(apps.find((a) => a.id === selectedId) ?? null);
  // Re-render relative times ("3 minutes ago") once a minute.
  let now = $state(Date.now());
  let error = $state("");
  let notice = $state("");
  const emptyForm = () => ({
    company: "", position: "", url: "", location: "", salary: "", job_description: "", notes: "", source: "manual",
  });
  let form = $state(emptyForm());
  let showDetails = $state(false);
  let importProblem = $state("");
  let formError = $state("");
  let importing = $state(false);
  let dragId: number | null = null;

  async function load() {
    try { apps = await invoke<App[]>("list_applications"); bump(); }
    catch (e) { error = String(e); }
  }

  async function importUrl() {
    if (!form.url.trim()) return;
    importing = true; error = ""; notice = ""; importProblem = ""; formError = "";
    try {
      const j = await invoke<{
        company: string; position: string; url: string; location: string | null; salary: string | null;
        job_description: string | null; partial: boolean;
      }>("import_job", { url: form.url.trim() });
      form.company = j.company || form.company;
      form.position = j.position || form.position;
      form.url = j.url;
      form.location = j.location ?? form.location;
      form.salary = j.salary ?? form.salary;
      form.job_description = j.job_description ?? form.job_description;
      form.source = "import";
      showDetails = true;
      notice = !form.job_description.trim()
        ? "Imported, but the page gave no job description. Paste it into the description box below (ATS scoring and tailoring need it), then click Add."
        : j.partial
          ? "Only some details were available. Check them below, then click Add."
          : "Imported. Review the details below, then click Add.";
    } catch (e) {
      // Fall back to entering the opportunity by hand; the link stays in the form.
      importProblem = String(e);
      showDetails = true;
    }
    importing = false;
  }

  async function add(e: Event) {
    e.preventDefault();
    formError = "";
    const missing = [!form.company.trim() && "company", !form.position.trim() && "position"].filter(Boolean);
    if (missing.length) {
      formError = `Enter the ${missing.join(" and ")} to add this opportunity.`;
      return;
    }
    try {
      await invoke("add_application", {
        app: {
          company: form.company.trim(),
          position: form.position.trim(),
          url: form.url.trim() || null,
          source: form.source,
          location: form.location.trim() || null,
          salary: form.salary.trim() || null,
          notes: form.notes.trim() || null,
          job_description: form.job_description.trim() || null,
        },
      });
      form = emptyForm();
      showDetails = false; importProblem = ""; notice = "";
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

  let resumeError = $state("");
  let resumeNotice = $state("");
  let importingResume = $state(false);

  async function importResumeFrom(path: string) {
    importingResume = true; resumeError = ""; resumeNotice = "";
    try {
      const r = await invoke<Resume>("import_resume", { path });
      resumePath = "";
      resumeNotice = `Imported "${r.name}".`;
      await loadResumes();
    } catch (e) { resumeError = String(e); }
    importingResume = false;
  }

  async function chooseResume() {
    resumeError = "";
    try {
      const picked = await pickFile({
        multiple: false,
        directory: false,
        filters: [{ name: "Resume", extensions: ["pdf", "docx", "md", "txt"] }],
      });
      if (typeof picked === "string") await importResumeFrom(picked);
    } catch (e) { resumeError = String(e); }
  }

  function importResume() {
    return importResumeFrom(resumePath.trim());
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

  onMount(() => {
    load(); loadResumes();
    const tick = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(tick);
  });
</script>

<main>
  <header>
    <h1>Job Tracker</h1>
    <ThemeToggle />
  </header>

  <div class="tabs" role="tablist" aria-label="Sections">
    {#each TABS as name}
      <button role="tab" aria-selected={tab === name} class={{ active: tab === name }} onclick={() => (tab = name)}>{name}</button>
    {/each}
  </div>

  {#if error || notice}
    <div class={["banner", error && "bad"]} role="status">
      <span>{error || notice}</span>
      <button class="link" onclick={() => { error = ""; notice = ""; }} aria-label="Dismiss">✕</button>
    </div>
  {/if}

  {#if tab === "Board"}
  <RemindersPanel version={dataVersion} onopen={(id) => (selectedId = id)} onchanged={bump} />

  <form class="addform" onsubmit={add}>
    <div class="row">
      <input placeholder="Company" bind:value={form.company} />
      <input placeholder="Position" bind:value={form.position} />
      <input placeholder="Link to opportunity" bind:value={form.url} />
      <button type="button" onclick={importUrl} disabled={importing || !form.url.trim()}>
        {importing ? "Importing…" : "Import from link"}
      </button>
      <button type="button" class="secondary" onclick={() => (showDetails = !showDetails)} aria-expanded={showDetails}>
        {showDetails ? "Hide details" : "Details…"}
      </button>
      <button type="submit">Add</button>
    </div>

    {#if importProblem}
      <div class="callout" role="alert">
        <strong>Couldn't import that link.</strong> {importProblem}
        <br />Fill in the company and position above, paste the job description below if you have it, then click Add.
      </div>
    {/if}

    {#if showDetails}
      <div class="details">
        <div class="row">
          <input placeholder="Location (optional)" bind:value={form.location} />
          <input placeholder="Salary (optional)" bind:value={form.salary} />
        </div>
        <textarea rows="6" placeholder="Job description: paste it here to score and tailor your resume against this job" bind:value={form.job_description}></textarea>
        {#if !form.job_description.trim()}
          <p class="muted">Without a job description, ATS scoring and Claude tailoring are unavailable for this opportunity.</p>
        {/if}
        <textarea rows="2" placeholder="Notes (optional)" bind:value={form.notes}></textarea>
      </div>
    {/if}

    {#if formError}<p class="error">{formError}</p>{/if}
  </form>

  <div class="board">
    {#each STATUSES as status}
      <section role="list"
        ondragover={(e) => { e.preventDefault(); if (e.dataTransfer) e.dataTransfer.dropEffect = "move"; }}
        ondrop={(e) => { e.preventDefault(); if (dragId !== null) move(dragId, status); dragId = null; }}
      >
        <h2>{status} <span>{apps.filter((a) => a.status === status).length}</span></h2>
        {#each apps.filter((a) => a.status === status) as a (a.id)}
          <!-- The title button gives keyboard users the same action as clicking the card. -->
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="card" draggable="true" ondragstart={(e) => { dragId = a.id; if (e.dataTransfer) { e.dataTransfer.effectAllowed = "move"; e.dataTransfer.setData("text/plain", String(a.id)); } }} onclick={() => (selectedId = a.id)}>
            <button class="title" onclick={(e) => { e.stopPropagation(); selectedId = a.id; }}>{a.position}</button>
            <div>{a.company}</div>
            <div class="stamp" title="Added {formatDateTime(a.created_at)} · Updated {formatDateTime(a.updated_at)}">
              {#if a.applied_at && a.status !== "Saved"}Applied {formatDate(a.applied_at)} · {/if}Updated {formatRelative(a.updated_at, now)}
            </div>
            <footer>
              {#if a.url}<button class="link" onclick={(e) => { e.stopPropagation(); openUrl(a.url!); }}>Open</button>{/if}
              <button class="link" onclick={(e) => { e.stopPropagation(); remove(a.id); }}>Delete</button>
            </footer>
          </div>
        {/each}
      </section>
    {/each}
  </div>
  {:else if tab === "Dashboard"}
    <DashboardPanel version={dataVersion} />
  {:else if tab === "Resumes"}
  <section class="panel">
    <h2>Resumes &amp; ATS score</h2>
    <div class="row">
      <button type="button" onclick={chooseResume} disabled={importingResume}>
        {importingResume ? "Importing…" : "Choose resume file…"}
      </button>
      <span class="muted">.pdf, .docx, .md or .txt</span>
    </div>
    <form onsubmit={(e) => { e.preventDefault(); importResume(); }}>
      <input placeholder="…or type a path, e.g. ~/Documents/cv.pdf" bind:value={resumePath} />
      <button type="submit" disabled={importingResume || !resumePath.trim()}>Import path</button>
    </form>
    {#if resumeError}<p class="error">{resumeError}</p>{/if}
    {#if resumeNotice}<p class="okmsg">{resumeNotice}</p>{/if}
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
  {:else}
    <SettingsPanel />
  {/if}

  {#if selected}
    <ApplicationModal app={selected} onclose={() => (selectedId = null)} onchanged={load} onreminders={bump} />
  {/if}
</main>

<style>
  main { padding: 1rem; }
  .tabs { display: flex; gap: .25rem; border-bottom: 1px solid var(--border); margin-bottom: 1rem; }
  .tabs button { background: none; border: 0; border-bottom: 2px solid transparent; padding: .5rem .9rem; color: var(--muted); cursor: pointer; font: inherit; }
  .tabs button.active { color: var(--fg); border-bottom-color: var(--accent); font-weight: 600; }
  header { display: flex; justify-content: space-between; align-items: center; margin-bottom: 1rem; }
  h1 { margin: 0; }
  form { display: flex; gap: .5rem; margin-bottom: 1rem; }
  .addform { flex-direction: column; }
  .addform .row { margin: 0; }
  .details { display: flex; flex-direction: column; gap: .5rem; }
  textarea { padding: .5rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); font: inherit; resize: vertical; }
  .secondary { background: var(--surface); color: var(--fg); border: 1px solid var(--border); }
  .callout { background: var(--warn-bg); color: var(--warn-fg); padding: .6rem .9rem; border-radius: 6px; }
  input, select { padding: .5rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); }
  input { flex: 1; }
  input::placeholder { color: var(--muted); }
  button { padding: .5rem 1rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  button:disabled { opacity: .5; cursor: default; }
  .board { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(200px, 1fr); gap: .75rem; overflow-x: auto; }
  section { background: var(--column); border-radius: 8px; padding: .5rem; min-height: 60vh; }
  h2 { font-size: .9rem; margin: .25rem; display: flex; justify-content: space-between; }
  .card { background: var(--surface); border-radius: 6px; padding: .6rem; margin-bottom: .5rem; cursor: grab; box-shadow: 0 1px 2px var(--shadow); }
  footer { margin-top: .4rem; display: flex; gap: .5rem; }
  .stamp { margin-top: .25rem; font-size: .75rem; color: var(--muted); }
  .card:hover { outline: 1px solid var(--accent); }
  .title { background: none; color: inherit; padding: 0; font-weight: 700; text-align: left; font-size: 1rem; }
  .link { background: none; color: var(--accent); padding: 0; }
  .panel { margin-top: 1.5rem; min-height: 0; background: var(--surface); }
  .row { display: flex; gap: .5rem; margin: .5rem 0; }
  .big { font-size: 1.2rem; }
  .error { color: var(--danger); }
  .okmsg { color: var(--add-fg); background: var(--add-bg); padding: .4rem .6rem; border-radius: 6px; }
  .muted { color: var(--muted); font-size: .85rem; align-self: center; }
  .banner {
    position: sticky; top: 0; z-index: 10; display: flex; justify-content: space-between; align-items: center; gap: 1rem;
    margin-bottom: 1rem; padding: .6rem .9rem; border-radius: 6px; background: var(--add-bg); color: var(--add-fg);
  }
  .banner.bad { background: var(--del-bg); color: var(--del-fg); }
  .banner .link { color: inherit; }
</style>
