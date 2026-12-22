<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  type Config = { enabled: boolean; command: string; args: string[]; tool: string; id_argument: string; timeout_secs: number };

  let config = $state<Config>({ enabled: false, command: "", args: [], tool: "get_job_details", id_argument: "job_id", timeout_secs: 90 });
  let argsText = $state("");
  let envText = $state("");
  let mcpMsg = $state("");
  let mcpErr = $state("");
  let busy = $state(false);

  let exportPath = $state("~/job-tracker.csv");
  let backupPath = $state("~/job-tracker-backup.sqlite");
  let dataMsg = $state("");
  let dataErr = $state("");

  onMount(async () => {
    try {
      const s = await invoke<{ config: Config; env_text: string }>("get_mcp_config");
      config = s.config;
      argsText = s.config.args.join("\n");
      envText = s.env_text;
    } catch (e) { mcpErr = String(e); }
  });

  async function save(e?: Event) {
    e?.preventDefault();
    mcpMsg = ""; mcpErr = "";
    config.args = argsText.split("\n").map((l) => l.trim()).filter(Boolean);
    try {
      await invoke("save_mcp_config", { config, envText });
      const s = await invoke<{ config: Config; env_text: string }>("get_mcp_config");
      envText = s.env_text;
      mcpMsg = "Saved.";
      return true;
    } catch (err) { mcpErr = String(err); return false; }
  }

  async function test() {
    busy = true;
    if (await save()) {
      mcpMsg = ""; 
      try {
        const r = await invoke<{ tools: string[]; tool_found: boolean }>("test_mcp");
        mcpMsg = r.tool_found
          ? `Connected. Tool "${config.tool}" is available (${r.tools.length} tools in total).`
          : `Connected, but there is no tool named "${config.tool}". Available: ${r.tools.join(", ") || "none"}.`;
      } catch (err) { mcpErr = String(err); }
    }
    busy = false;
  }

  async function run(cmd: "export_csv" | "backup_database", path: string) {
    dataMsg = ""; dataErr = "";
    try { dataMsg = `Written to ${await invoke<string>(cmd, { path })}`; }
    catch (e) { dataErr = String(e); }
  }
</script>

<div class="settings">
  <section>
    <h3>LinkedIn through an MCP server (optional)</h3>
    <p class="warn">
      Off by default. Community LinkedIn servers log in with your account and scrape pages, which LinkedIn's terms
      forbid and which can restrict your account. Use at your own risk, ideally with a throwaway account. The
      app asks this server only for LinkedIn links, and only when reading the public page failed or had no description.
    </p>
    <form onsubmit={save}>
      <label class="check"><input type="checkbox" bind:checked={config.enabled} /> Use the MCP server when importing LinkedIn links</label>
      <label>Command <input bind:value={config.command} placeholder="uvx" /></label>
      <label>Arguments, one per line <textarea rows="3" bind:value={argsText} placeholder="linkedin-scraper-mcp"></textarea></label>
      <label>
        Environment variables, one <code>KEY=value</code> per line
        <textarea rows="3" bind:value={envText} placeholder="LINKEDIN_COOKIE=..."></textarea>
      </label>
      <p class="muted">Stored in the system keyring, not in the database. Saved values show as ********; leave them to keep them.</p>
      <div class="three">
        <label>Tool name <input bind:value={config.tool} /></label>
        <label>Job id argument <input bind:value={config.id_argument} /></label>
        <label>Timeout (s) <input type="number" min="5" max="600" bind:value={config.timeout_secs} /></label>
      </div>
      <div class="row">
        <button type="submit">Save</button>
        <button type="button" class="secondary" onclick={test} disabled={busy || !config.command.trim()}>
          {busy ? "Testing…" : "Save and test connection"}
        </button>
      </div>
    </form>
    {#if mcpErr}<p class="error" role="alert">{mcpErr}</p>{/if}
    {#if mcpMsg}<p class="okmsg">{mcpMsg}</p>{/if}
  </section>

  <section>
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
  </section>
</div>

<style>
  .settings { display: flex; flex-direction: column; gap: 1.1rem; max-width: 46rem; }
  section { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: .9rem 1.1rem; }
  h3 { margin: 0 0 .5rem; font-size: .95rem; }
  form { display: flex; flex-direction: column; gap: .6rem; margin-top: .5rem; }
  label { display: flex; flex-direction: column; gap: .2rem; font-size: .85rem; color: var(--muted); }
  label.check { flex-direction: row; align-items: center; gap: .5rem; color: inherit; }
  input, textarea { padding: .45rem .6rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); font: inherit; }
  input[type="checkbox"] { padding: 0; }
  .three { display: grid; grid-template-columns: 2fr 2fr 1fr; gap: .6rem; }
  .row { display: flex; gap: .5rem; }
  button { padding: .45rem .9rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  button.secondary { background: var(--column); color: inherit; }
  button:disabled { opacity: .55; cursor: default; }
  .warn { background: var(--warn-bg); color: var(--warn-fg); padding: .5rem .7rem; border-radius: 6px; font-size: .85rem; margin: 0; }
  .muted { color: var(--muted); font-size: .8rem; margin: 0; }
  .error { color: var(--danger); margin: .3rem 0 0; }
  .okmsg { color: var(--add-fg); margin: .3rem 0 0; }
</style>
