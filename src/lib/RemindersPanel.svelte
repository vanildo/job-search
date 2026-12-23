<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { formatDateTime, formatRelative, parseTs } from "#lib/time.ts";

  type Reminder = { id: number; application_id: number; company: string; position: string; due_at: string; note: string; done: boolean };

  let { version, onopen, onchanged }: { version: number; onopen: (applicationId: number) => void; onchanged: () => void } = $props();

  let reminders = $state<Reminder[]>([]);
  let error = $state("");
  let now = $state(Date.now());

  async function load() {
    try { reminders = await invoke<Reminder[]>("list_reminders", { openOnly: true }); }
    catch (e) { error = String(e); }
  }

  $effect(() => { version; load(); });

  onMount(() => {
    const tick = setInterval(() => { now = Date.now(); load(); }, 60_000);
    return () => clearInterval(tick);
  });

  const overdue = (r: Reminder) => (parseTs(r.due_at)?.getTime() ?? Infinity) <= now;

  async function done(id: number) {
    try { await invoke("set_reminder_done", { id, done: true }); await load(); onchanged(); }
    catch (e) { error = String(e); }
  }

  async function remove(id: number) {
    try { await invoke("delete_reminder", { id }); await load(); onchanged(); }
    catch (e) { error = String(e); }
  }
</script>

{#if reminders.length || error}
  <section class="reminders" aria-label="Reminders">
    <h2>Reminders <span>{reminders.length}</span></h2>
    {#if error}<p class="error">{error}</p>{/if}
    <ul>
      {#each reminders as r (r.id)}
        <li class={{ overdue: overdue(r) }}>
          <button class="link who" onclick={() => onopen(r.application_id)}>{r.position} · {r.company}</button>
          <span class="when" title={formatDateTime(r.due_at)}>
            {overdue(r) ? "Overdue" : "Due"} {formatRelative(r.due_at, now)}
          </span>
          {#if r.note}<span class="note">{r.note}</span>{/if}
          <span class="actions">
            <button class="link" onclick={() => done(r.id)}>Done</button>
            <button class="link" onclick={() => remove(r.id)}>Delete</button>
          </span>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .reminders { margin-bottom: 1rem; padding: .6rem .8rem; border-radius: 8px; background: var(--surface); border: 1px solid var(--border); }
  h2 { font-size: .9rem; margin: 0 0 .4rem; display: flex; gap: .5rem; align-items: baseline; }
  h2 span { color: var(--muted); font-weight: 400; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: .35rem; }
  li { display: flex; flex-wrap: wrap; gap: .25rem .8rem; align-items: baseline; padding: .3rem .5rem; border-radius: 6px; }
  li.overdue { background: var(--warn-bg); color: var(--warn-fg); }
  .who { font-weight: 600; text-align: left; }
  .when, .note { font-size: .85rem; }
  .note { color: var(--muted); }
  li.overdue .note { color: inherit; }
  .actions { margin-left: auto; display: flex; gap: .5rem; }
  .link { background: none; border: 0; color: var(--accent); padding: 0; cursor: pointer; font: inherit; }
  li.overdue .link { color: inherit; text-decoration: underline; }
  .error { color: var(--danger); }
</style>
