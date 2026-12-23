<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import { STATUSES, type App, type StatusChange } from "#lib/types.ts";
  import { formatDateTime, formatRelative, localInputValue, localInputToIso } from "#lib/time.ts";

  type Reminder = { id: number; application_id: number; due_at: string; note: string; done: boolean };

  let { app, onclose, onchanged, onreminders = () => {} }: {
    app: App; onclose: () => void; onchanged: () => void | Promise<void>; onreminders?: () => void;
  } = $props();

  let reminders = $state<Reminder[]>([]);
  let remDue = $state(localInputValue(3));
  let remNote = $state("");

  async function loadReminders() {
    try {
      const all = await invoke<Reminder[]>("list_reminders", { openOnly: false });
      reminders = all.filter((r) => r.application_id === app.id);
    } catch (e) { error = String(e); }
  }

  async function addReminder(e: Event) {
    e.preventDefault();
    error = "";
    try {
      await invoke("add_reminder", { applicationId: app.id, dueAt: localInputToIso(remDue), note: remNote });
      remNote = "";
      await loadReminders();
      onreminders();
    } catch (err) { error = String(err instanceof Error ? err.message : err); }
  }

  async function finishReminder(id: number, done: boolean) {
    try { await invoke("set_reminder_done", { id, done }); await loadReminders(); onreminders(); }
    catch (e) { error = String(e); }
  }

  async function dropReminder(id: number) {
    try { await invoke("delete_reminder", { id }); await loadReminders(); onreminders(); }
    catch (e) { error = String(e); }
  }

  let dialog: HTMLDialogElement;
  let editing = $state(false);
  let confirmDelete = $state(false);
  let saving = $state(false);
  let error = $state("");
  let history = $state<StatusChange[]>([]);
  let draft = $state({ company: "", position: "", url: "", location: "", salary: "", notes: "", job_description: "" });

  onMount(() => {
    loadReminders();
    dialog.showModal();
  });

  // Reload the timeline whenever the application changes (status moves bump updated_at).
  $effect(() => {
    app.updated_at;
    loadHistory();
  });

  async function loadHistory() {
    try { history = await invoke<StatusChange[]>("application_history", { id: app.id }); }
    catch (e) { error = String(e); }
  }

  function startEdit() {
    draft = {
      company: app.company,
      position: app.position,
      url: app.url ?? "",
      location: app.location ?? "",
      salary: app.salary ?? "",
      notes: app.notes ?? "",
      job_description: app.job_description ?? "",
    };
    error = "";
    editing = true;
  }

  async function save(e: Event) {
    e.preventDefault();
    if (!draft.company.trim() || !draft.position.trim()) {
      error = "Company and position are required.";
      return;
    }
    saving = true; error = "";
    try {
      await invoke("update_application", { id: app.id, update: draft });
      editing = false;
      await onchanged();
    } catch (e) { error = String(e); }
    saving = false;
  }

  async function changeStatus(e: Event) {
    const status = (e.currentTarget as HTMLSelectElement).value;
    error = "";
    try { await invoke("set_status", { id: app.id, status }); await onchanged(); }
    catch (e) { error = String(e); }
  }

  async function remove() {
    if (!confirmDelete) { confirmDelete = true; return; }
    try { await invoke("delete_application", { id: app.id }); await onchanged(); dialog.close(); }
    catch (e) { error = String(e); }
  }

  // Esc while editing leaves edit mode instead of closing the window.
  function oncancel(e: Event) {
    if (editing) { e.preventDefault(); editing = false; }
  }

  // A click on the backdrop lands on the <dialog> itself.
  function onbackdrop(e: MouseEvent) {
    if (e.target === dialog && !editing) dialog.close();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} {oncancel} onclose={onclose} onclick={onbackdrop} aria-labelledby="modal-title">
  <header>
    <div>
      <h2 id="modal-title">{app.position}</h2>
      <div class="company">{app.company}</div>
    </div>
    <button class="icon" onclick={() => dialog.close()} aria-label="Close">✕</button>
  </header>

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if editing}
    <form onsubmit={save}>
      <label>Position <input bind:value={draft.position} required /></label>
      <label>Company <input bind:value={draft.company} required /></label>
      <label>Link <input type="url" bind:value={draft.url} placeholder="https://…" /></label>
      <div class="two">
        <label>Location <input bind:value={draft.location} /></label>
        <label>Salary <input bind:value={draft.salary} /></label>
      </div>
      <label>Job description <textarea rows="10" bind:value={draft.job_description}></textarea></label>
      <label>Notes <textarea rows="3" bind:value={draft.notes}></textarea></label>
      <footer>
        <button type="button" class="secondary" onclick={() => (editing = false)}>Cancel</button>
        <button type="submit" disabled={saving}>{saving ? "Saving…" : "Save changes"}</button>
      </footer>
    </form>
  {:else}
    <div class="toolbar">
      <label class="inline">Status
        <select value={app.status} onchange={changeStatus}>
          {#each STATUSES as s}<option value={s}>{s}</option>{/each}
        </select>
      </label>
      {#if app.url}<button class="secondary" onclick={() => openUrl(app.url!)}>Open link</button>{/if}
      <button onclick={startEdit}>Edit</button>
    </div>

    <dl>
      <dt>Location</dt><dd>{app.location || "—"}</dd>
      <dt>Salary</dt><dd>{app.salary || "—"}</dd>
      <dt>Source</dt><dd>{app.source}</dd>
      <dt>Added</dt><dd title={app.created_at}>{formatDateTime(app.created_at)} <span class="muted">({formatRelative(app.created_at)})</span></dd>
      <dt>Applied</dt><dd title={app.applied_at ?? ""}>{app.applied_at ? formatDateTime(app.applied_at) : "—"}</dd>
      <dt>Updated</dt><dd title={app.updated_at}>{formatDateTime(app.updated_at)} <span class="muted">({formatRelative(app.updated_at)})</span></dd>
      {#if app.url}<dt>Link</dt><dd class="url">{app.url}</dd>{/if}
    </dl>

    <h3>Job description</h3>
    {#if app.job_description}
      <pre>{app.job_description}</pre>
    {:else}
      <p class="muted">No job description. Add one with Edit to enable ATS scoring and tailoring.</p>
    {/if}

    {#if app.notes}
      <h3>Notes</h3>
      <pre>{app.notes}</pre>
    {/if}

    <h3>Reminders</h3>
    {#if reminders.length}
      <ul class="reminders">
        {#each reminders as r (r.id)}
          <li class={{ done: r.done }}>
            <input type="checkbox" checked={r.done} onchange={(e) => finishReminder(r.id, e.currentTarget.checked)} aria-label="Done" />
            <span>{formatDateTime(r.due_at)}{#if r.note} · {r.note}{/if}</span>
            <button class="icon" onclick={() => dropReminder(r.id)} aria-label="Delete reminder">✕</button>
          </li>
        {/each}
      </ul>
    {/if}
    <form class="remform" onsubmit={addReminder}>
      <input type="datetime-local" bind:value={remDue} required aria-label="Remind me at" />
      <input placeholder="Note (optional), e.g. email the recruiter" bind:value={remNote} />
      <button type="submit">Add reminder</button>
    </form>

    <h3>History</h3>
    <ol class="timeline">
      {#each history as h}
        <li><strong>{h.status}</strong> <span class="muted" title={h.changed_at}>{formatDateTime(h.changed_at)}</span></li>
      {/each}
    </ol>

    <footer class="danger-zone">
      {#if confirmDelete}
        <span>Delete this opportunity and its saved resume versions?</span>
        <button class="secondary" onclick={() => (confirmDelete = false)}>Keep</button>
      {/if}
      <button class="danger" onclick={remove}>{confirmDelete ? "Yes, delete" : "Delete"}</button>
    </footer>
  {/if}
</dialog>

<style>
  .reminders { list-style: none; margin: 0 0 .5rem; padding: 0; display: flex; flex-direction: column; gap: .3rem; }
  .reminders li { display: flex; gap: .5rem; align-items: center; }
  .reminders li.done span { text-decoration: line-through; color: var(--muted); }
  .reminders li span { flex: 1; }
  .remform { display: flex; gap: .5rem; flex-wrap: wrap; }
  .remform input[placeholder] { flex: 1; min-width: 12rem; }
  dialog {
    width: min(720px, 94vw);
    max-height: 90vh;
    padding: 1.25rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    color: var(--fg);
    box-shadow: 0 10px 40px var(--shadow);
    overflow: auto;
  }
  dialog::backdrop { background: rgb(0 0 0 / 55%); }
  header { display: flex; justify-content: space-between; align-items: flex-start; gap: 1rem; }
  h2 { margin: 0; font-size: 1.2rem; }
  h3 { margin: 1.1rem 0 .3rem; font-size: .9rem; }
  .company { color: var(--muted); }
  .toolbar { display: flex; gap: .5rem; align-items: center; margin: .9rem 0; }
  .toolbar .inline { margin-right: auto; }
  label { display: flex; flex-direction: column; gap: .25rem; font-size: .85rem; color: var(--muted); }
  label.inline { flex-direction: row; align-items: center; gap: .5rem; }
  form { display: flex; flex-direction: column; gap: .7rem; margin-top: .8rem; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: .7rem; }
  input, select, textarea {
    padding: .5rem; border: 1px solid var(--border); border-radius: 6px;
    background: var(--surface); color: var(--fg); font: inherit;
  }
  textarea { resize: vertical; }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: .3rem 1rem; margin: 0; }
  dt { color: var(--muted); }
  dd { margin: 0; }
  .url { overflow-wrap: anywhere; }
  .muted { color: var(--muted); }
  pre {
    white-space: pre-wrap; overflow-wrap: anywhere; margin: 0; max-height: 40vh; overflow: auto;
    padding: .6rem; border-radius: 6px; background: var(--column); font: inherit;
  }
  .timeline { margin: 0; padding-left: 1.2rem; display: flex; flex-direction: column; gap: .2rem; }
  footer { display: flex; justify-content: flex-end; align-items: center; gap: .5rem; margin-top: 1rem; }
  .danger-zone { border-top: 1px solid var(--border); padding-top: .8rem; }
  button { padding: .5rem 1rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  button:disabled { opacity: .5; cursor: default; }
  .secondary { background: var(--surface); color: var(--fg); border: 1px solid var(--border); }
  .danger { background: var(--danger); color: #fff; }
  .icon { background: none; color: var(--muted); padding: .2rem .5rem; font-size: 1rem; }
  .error { color: var(--del-fg); background: var(--del-bg); padding: .5rem .7rem; border-radius: 6px; }
</style>
