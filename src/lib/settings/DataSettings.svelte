<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  let exportPath = $state("~/job-tracker.csv");
  let backupPath = $state("~/job-tracker-backup.sqlite");
  let dataMsg = $state("");
  let dataErr = $state("");

  async function run(cmd: "export_csv" | "backup_database", path: string) {
    dataMsg = ""; dataErr = "";
    try { dataMsg = `Written to ${await invoke<string>(cmd, { path })}`; }
    catch (e) { dataErr = String(e); }
  }
</script>

<h3>Export and backup</h3>
<form onsubmit={(e) => { e.preventDefault(); run("export_csv", exportPath); }}>
  <input bind:value={exportPath} aria-label="CSV path" />
  <button type="submit">Export opportunities to CSV</button>
</form>
<form onsubmit={(e) => { e.preventDefault(); run("backup_database", backupPath); }}>
  <input bind:value={backupPath} aria-label="Backup path" />
  <button type="submit">Back up the database</button>
</form>
<p class="muted">Backups replace an existing file at that path. Backup works with the SQLite backend.</p>
{#if dataErr}<p class="error" role="alert">{dataErr}</p>{/if}
{#if dataMsg}<p class="okmsg">{dataMsg}</p>{/if}

<style>
  h3 { margin: 0 0 .5rem; font-size: .95rem; }
  form { display: flex; flex-direction: column; gap: .6rem; margin-top: .5rem; }
  input { padding: .45rem .6rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); font: inherit; }
  button { padding: .45rem .9rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  button:disabled { opacity: .55; cursor: default; }
  .muted { color: var(--muted); font-size: .8rem; margin: 0; }
  .error { color: var(--danger); margin: .3rem 0 0; }
  .okmsg { color: var(--add-fg); margin: .3rem 0 0; }
</style>
