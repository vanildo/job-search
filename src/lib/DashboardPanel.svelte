<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { formatDate } from "#lib/time.ts";

  type Stats = {
    total: number;
    by_status: [string, number][];
    funnel: { stage: string; reached: number; pct_of_previous: number | null }[];
    applied: number;
    responded: number;
    response_rate: number | null;
    by_source: { source: string; total: number; applied: number; responded: number; response_rate: number | null }[];
    avg_days_in_stage: { status: string; avg_days: number; samples: number }[];
    weekly: { week_start: string; applied: number }[];
    weekly_goal: number;
    applied_this_week: number;
  };

  let { version }: { version: number } = $props();

  let stats = $state<Stats | null>(null);
  let error = $state("");
  let goalInput = $state(5);

  async function load() {
    try {
      stats = await invoke<Stats>("dashboard_stats");
      goalInput = stats.weekly_goal;
    } catch (e) { error = String(e); }
  }

  $effect(() => { version; load(); });

  async function saveGoal(e: Event) {
    e.preventDefault();
    error = "";
    try { await invoke("set_weekly_goal", { goal: Number(goalInput) }); await load(); }
    catch (e) { error = String(e); }
  }

  const pct = (n: number | null) => (n === null ? "n/a" : `${n}%`);
  const maxWeek = $derived(Math.max(1, stats?.weekly_goal ?? 1, ...(stats?.weekly.map((w) => w.applied) ?? [0])));
  const topFunnel = $derived(Math.max(1, stats?.funnel[0]?.reached ?? 1));
</script>

<div class="dash">
  {#if error}<p class="error">{error}</p>{/if}

  {#if stats && stats.total === 0}
    <p class="muted">Nothing to show yet. Add an opportunity on the Board tab.</p>
  {:else if stats}
    <div class="cards">
      <div class="card"><span class="num">{stats.total}</span><span>Opportunities</span></div>
      <div class="card"><span class="num">{stats.applied}</span><span>Applied</span></div>
      <div class="card"><span class="num">{stats.responded}</span><span>Heard back</span></div>
      <div class="card"><span class="num">{pct(stats.response_rate)}</span><span>Response rate</span></div>
    </div>

    <section>
      <h3>This week</h3>
      <p>
        <strong>{stats.applied_this_week}</strong> of {stats.weekly_goal} applications
        {#if stats.applied_this_week >= stats.weekly_goal}<span class="ok">goal reached</span>{/if}
      </p>
      <div class="goal" role="progressbar" aria-valuemin="0" aria-valuemax={stats.weekly_goal} aria-valuenow={stats.applied_this_week}>
        <div class="fill" style:width="{Math.min(100, (stats.applied_this_week / stats.weekly_goal) * 100)}%"></div>
      </div>
      <form onsubmit={saveGoal}>
        <label>Weekly goal <input type="number" min="1" max="1000" bind:value={goalInput} /></label>
        <button type="submit">Save</button>
      </form>
    </section>

    <section>
      <h3>Applications per week</h3>
      <div class="weeks" role="img" aria-label="Applications per week, last {stats.weekly.length} weeks">
        {#each stats.weekly as w}
          <div class="week" title="Week of {formatDate(w.week_start + 'T00:00:00Z')}: {w.applied}">
            <span class="count">{w.applied}</span>
            <div class="bar" style:height="{(w.applied / maxWeek) * 100}%"></div>
            <span class="label">{formatDate(w.week_start + "T12:00:00Z").replace(/,? \d{4}$/, "")}</span>
          </div>
        {/each}
        <div class="goalline" style:bottom="calc({(stats.weekly_goal / maxWeek) * 100}% * 0.62 + 1.6rem)" title="Goal: {stats.weekly_goal}"></div>
      </div>
    </section>

    <section>
      <h3>Funnel</h3>
      <p class="muted">Counts every opportunity that reached a stage or went past it.</p>
      {#each stats.funnel as f}
        <div class="frow">
          <span class="stage">{f.stage}</span>
          <div class="track"><div class="fill" style:width="{(f.reached / topFunnel) * 100}%"></div></div>
          <span class="val">{f.reached}{#if f.pct_of_previous !== null} <span class="muted">({f.pct_of_previous}%)</span>{/if}</span>
        </div>
      {/each}
    </section>

    <div class="two">
      <section>
        <h3>Response rate by source</h3>
        {#if stats.by_source.length}
          <table>
            <thead><tr><th>Source</th><th>Total</th><th>Applied</th><th>Heard back</th><th>Rate</th></tr></thead>
            <tbody>
              {#each stats.by_source as s}
                <tr><td>{s.source}</td><td>{s.total}</td><td>{s.applied}</td><td>{s.responded}</td><td>{pct(s.response_rate)}</td></tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </section>

      <section>
        <h3>Average time in a stage</h3>
        {#if stats.avg_days_in_stage.length}
          <table>
            <thead><tr><th>Stage</th><th>Days</th><th>Samples</th></tr></thead>
            <tbody>
              {#each stats.avg_days_in_stage as t}
                <tr><td>{t.status}</td><td>{t.avg_days}</td><td>{t.samples}</td></tr>
              {/each}
            </tbody>
          </table>
        {:else}
          <p class="muted">Appears once an opportunity has moved between stages.</p>
        {/if}
      </section>
    </div>

    <section>
      <h3>By current status</h3>
      <p class="chips">
        {#each stats.by_status as [status, n]}<span class="chip">{status} <strong>{n}</strong></span>{/each}
      </p>
    </section>
  {/if}
</div>

<style>
  .dash { display: flex; flex-direction: column; gap: 1.1rem; }
  section { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: .8rem 1rem; }
  h3 { margin: 0 0 .5rem; font-size: .9rem; }
  .cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: .75rem; }
  .card { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: .8rem 1rem; display: flex; flex-direction: column; }
  .num { font-size: 1.8rem; font-weight: 700; }
  .muted { color: var(--muted); font-size: .85rem; }
  .ok { color: var(--add-fg); background: var(--add-bg); padding: .1rem .5rem; border-radius: 999px; font-size: .8rem; margin-left: .4rem; }
  .goal, .track { height: .7rem; border-radius: 999px; background: var(--column); overflow: hidden; }
  .fill { height: 100%; background: var(--accent); border-radius: inherit; }
  form { display: flex; gap: .5rem; align-items: end; margin-top: .6rem; }
  label { display: flex; gap: .5rem; align-items: center; font-size: .85rem; color: var(--muted); }
  input { width: 5rem; padding: .4rem; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); color: var(--fg); }
  button { padding: .4rem .9rem; border: 0; border-radius: 6px; background: var(--accent); color: var(--accent-fg); cursor: pointer; }
  .weeks { position: relative; display: grid; grid-template-columns: repeat(8, 1fr); gap: .5rem; height: 10rem; align-items: end; }
  .week { display: flex; flex-direction: column; justify-content: flex-end; align-items: center; height: 100%; gap: .2rem; }
  .week .bar { width: 70%; min-height: 2px; background: var(--accent); border-radius: 4px 4px 0 0; }
  .week .count { font-size: .75rem; }
  .week .label { font-size: .7rem; color: var(--muted); white-space: nowrap; }
  .goalline { position: absolute; left: 0; right: 0; border-top: 2px dashed var(--muted); pointer-events: none; }
  .frow { display: grid; grid-template-columns: 6rem 1fr 7rem; gap: .6rem; align-items: center; margin: .3rem 0; }
  .stage { font-size: .85rem; }
  .val { font-size: .85rem; text-align: right; }
  .two { display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr)); gap: 1.1rem; }
  table { width: 100%; border-collapse: collapse; font-size: .85rem; }
  th, td { text-align: left; padding: .3rem .4rem; border-bottom: 1px solid var(--border); }
  th { color: var(--muted); font-weight: 600; }
  .chips { display: flex; flex-wrap: wrap; gap: .4rem; margin: 0; }
  .chip { background: var(--column); border-radius: 999px; padding: .15rem .7rem; font-size: .85rem; }
  .error { color: var(--danger); }
</style>
