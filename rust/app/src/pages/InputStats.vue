<script setup lang="ts">
// 键鼠统计 — counts only. The daemon owns the private input database; this page
// only asks for an aggregate for the selected dates (never a keystroke stream).
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { t as tx } from "../i18n";
import { num } from "../i18n/fmt";
import { api, type InputSummary } from "../lib/api";
import { INPUT_BOARD_VKS, inputKeyName } from "../lib/inputKeys";
import { change, previousRange, rangeOf, selFromQuery, selToQuery, sameSelQuery, today, ymd, type Period, type Sel } from "../lib/time";
import PeriodNav from "../components/PeriodNav.vue";
import KeyboardHeatmap from "../components/input/KeyboardHeatmap.vue";
import Icon from "../components/Icon.vue";
import { Card, Kbd, KpiCard, Skeleton } from "../components/ui";

const route = useRoute();
const router = useRouter();
const myPath = route.path;
const PERIODS: Period[] = ["day", "week", "month", "year", "custom"];

// ------------------------------------------------------------------ period (same URL contract as the other pages)
const readQuery = () => selFromQuery(route.query, "p", PERIODS, "day");
const init = readQuery();
const period = ref<Period>(init.period);
const anchor = ref<Date>(init.anchor);
const endD = ref<Date | null>(init.end);
const sel = computed<Sel>(() => ({ period: period.value, anchor: anchor.value, end: period.value === "custom" ? endD.value : null }));
watch(sel, (s) => {
  if (route.path !== myPath) return;
  const q = selToQuery(s, "p", "day", route.query);
  if (sameSelQuery(q, route.query, "p")) return;
  router.replace({ query: q });
});
watch(
  () => [route.query.p, route.query.d, route.query.s, route.query.e],
  () => {
    if (route.path !== myPath) return;
    const q = readQuery();
    if (q.period !== period.value) period.value = q.period;
    if (ymd(q.anchor) !== ymd(anchor.value)) anchor.value = q.anchor;
    const e = q.end ? ymd(q.end) : null;
    if (e !== (endD.value ? ymd(endD.value) : null)) endD.value = q.end;
  },
);
const range = computed(() => rangeOf(sel.value.period, sel.value.anchor, sel.value.end));
const rangeKey = computed(() => `${ymd(range.value.start)}|${ymd(range.value.end)}`);

// ------------------------------------------------------------------ data
const cur = ref<InputSummary | null>(null);
const prev = ref<InputSummary | null>(null);
const loading = ref(true);
const failed = ref(false);
let seq = 0;
let poll: ReturnType<typeof setInterval> | undefined;
let lastRefreshAt = 0;
let lastRefreshKey = "";

async function load(quiet = false): Promise<void> {
  const ticket = ++seq;
  if (!quiet) {
    loading.value = true;
    failed.value = false;
    cur.value = null;
    prev.value = null;
  }
  const r = range.value;
  const p = previousRange(sel.value.period, sel.value.anchor, sel.value.end);
  try {
    const [now, before] = await Promise.all([
      api.inputSummary(ymd(r.start), ymd(r.end)),
      api.inputSummary(ymd(p.start), ymd(p.end)),
    ]);
    if (ticket !== seq) return;
    cur.value = now;
    prev.value = before;
    failed.value = false;
  } catch {
    if (ticket !== seq) return;
    // A failed silent refresh keeps the last good view; a foreground failure explains itself.
    if (!quiet || !cur.value) {
      cur.value = null;
      prev.value = null;
      failed.value = true;
    }
  } finally {
    if (ticket === seq) loading.value = false;
  }
}

function refreshLatest(): void {
  if (document.hidden || loading.value || failed.value) return;
  if (ymd(range.value.end) !== ymd(today())) return;
  // focus and visibilitychange usually arrive together. Coalesce them (and a
  // poll tick landing at the same moment) into one request for this range.
  const now = Date.now();
  if (rangeKey.value === lastRefreshKey && now - lastRefreshAt < 1_000) return;
  lastRefreshKey = rangeKey.value;
  lastRefreshAt = now;
  void load(true);
}

watch(rangeKey, () => void load(), { immediate: true });
onMounted(() => {
  // The collector writes in small batches. Keep today's quiet refresh close to
  // real time, and refresh immediately on return from the tray/background.
  poll = setInterval(refreshLatest, 3_000);
  window.addEventListener("focus", refreshLatest);
  document.addEventListener("visibilitychange", refreshLatest);
});
onBeforeUnmount(() => {
  seq++;
  if (poll !== undefined) clearInterval(poll);
  window.removeEventListener("focus", refreshLatest);
  document.removeEventListener("visibilitychange", refreshLatest);
});

const sums = computed(() => cur.value?.totals ?? null);
type TotalsKey = keyof InputSummary["totals"];
function delta(k: TotalsKey): number | null | undefined {
  if (loading.value || !cur.value || !prev.value) return undefined;
  return change(cur.value.totals[k], prev.value.totals[k]);
}
const otherClicks = computed(() => (sums.value?.mclick ?? 0) + (sums.value?.xclick ?? 0));
const distanceParts = computed(() => {
  const mm = sums.value?.mouseMm ?? 0;
  if (mm >= 1_000_000) return { value: (mm / 1_000_000).toFixed(2), unit: "km" };
  if (mm >= 1000) return { value: num(Math.round(mm / 1000)), unit: "m" };
  return { value: num(Math.round(mm / 10)), unit: "cm" };
});

// ------------------------------------------------------------------ heatmap extras
const otherKeys = computed(() =>
  (cur.value?.keys ?? [])
    .filter((k) => !INPUT_BOARD_VKS.has(k.vk))
    .slice()
    .sort((a, b) => b.count - a.count),
);

// ------------------------------------------------------------------ shortcuts
const ranking = computed(() => {
  const all = cur.value?.shortcuts ?? [];
  const top = all[0]?.count ?? 1;
  return all.slice(0, 10).map((s, i) => ({ ...s, rank: i + 1, pct: Math.max(6, Math.round((s.count / top) * 100)) }));
});

// ------------------------------------------------------------------ clicks
const clickSegments = computed(() => {
  const t = sums.value;
  const total = t?.clicks ?? 0;
  const items = [
    { label: tx("input.mix.left"), value: t?.lclick ?? 0, color: "var(--chart-1)" },
    { label: tx("input.mix.right"), value: t?.rclick ?? 0, color: "var(--chart-7)" },
    { label: tx("input.mix.middle"), value: t?.mclick ?? 0, color: "var(--chart-5)" },
    { label: tx("input.mix.side"), value: t?.xclick ?? 0, color: "var(--chart-6)" },
  ];
  return items.map((s) => ({ ...s, pct: total > 0 ? Math.round((s.value / total) * 100) : 0 }));
});

// ------------------------------------------------------------------ rhythm (24 local hours)
const hours = computed<number[]>(() => cur.value?.hours ?? Array.from({ length: 24 }, () => 0));
const hourMax = computed(() => Math.max(1, ...hours.value));
const peak = computed(() => {
  const max = Math.max(0, ...hours.value);
  return max > 0 ? { hour: hours.value.indexOf(max), value: max } : null;
});
const pad2 = (n: number) => String(n).padStart(2, "0");
const hourRange = (h: number) => `${pad2(h)}:00–${pad2((h + 1) % 24)}:00`;
const hourTip = (h: number) => tx("input.rhythm.tip", { range: hourRange(h), n: num(hours.value[h] ?? 0) });
function barHeight(n: number): string {
  if (!n) return "0%";
  return `${Math.max(7, Math.round((n / hourMax.value) * 100))}%`;
}

const activeDays = computed(() => (loading.value ? "—" : num(sums.value?.activeDays ?? 0)));
</script>

<template>
  <Teleport to="#tb-title" defer>
    <span>{{ tx("input.title") }}</span>
  </Teleport>
  <Teleport to="#tb-period" defer>
    <PeriodNav v-model:period="period" v-model:anchor="anchor" v-model:end="endD" :periods="PERIODS" hotkeys size="sm" />
  </Teleport>

  <div class="input-page">
    <div v-if="failed" class="error-card" role="alert">
      <span class="error-icon"><Icon name="alert" :size="20" /></span>
      <strong>{{ tx("input.state.error") }}</strong>
      <p>{{ tx("input.state.hint") }}</p>
      <button type="button" class="retry" @click="load()">
        <Icon name="refresh" :size="13" :stroke="1.8" />
        <span>{{ tx("input.state.retry") }}</span>
      </button>
    </div>

    <template v-else>
      <div class="context">
        <span class="privacy"><Icon name="shield" :size="12" :stroke="1.7" />{{ tx("input.privacy") }}</span>
        <span class="active-days">{{ tx("input.activeDays", { days: activeDays }) }}</span>
      </div>

      <div class="kpis">
        <KpiCard
          :label="tx('input.metric.keys')"
          :value="num(sums?.keys ?? 0)"
          :delta="delta('keys')"
          :note="tx('input.metric.keysNote', { n: num(sums?.shortcuts ?? 0) })"
          :loading="loading"
          size="lg"
          color="var(--chart-1)"
        />
        <KpiCard
          :label="tx('input.metric.clicks')"
          :value="num(sums?.clicks ?? 0)"
          :delta="delta('clicks')"
          :note="tx('input.metric.clicksNote', { left: num(sums?.lclick ?? 0), right: num(sums?.rclick ?? 0), other: num(otherClicks) })"
          :loading="loading"
          size="lg"
          color="var(--chart-7)"
        />
        <KpiCard
          :label="tx('input.metric.scroll')"
          :value="num(sums?.scroll ?? 0)"
          :delta="delta('scroll')"
          :note="tx('input.metric.scrollNote')"
          :loading="loading"
          size="lg"
          color="var(--chart-5)"
        />
        <KpiCard
          :label="tx('input.metric.distance')"
          :value="distanceParts.value"
          :unit="distanceParts.unit"
          :delta="delta('mouseMm')"
          :note="tx('input.metric.distanceNote')"
          :loading="loading"
          size="lg"
          color="var(--chart-4)"
        />
      </div>

      <div class="input-grid">
        <Card fill class="heat-card" :title="tx('input.heat.title')" :description="tx('input.heat.desc')">
          <Skeleton v-if="loading" width="100%" :height="232" />
          <KeyboardHeatmap v-else :keys="cur?.keys ?? []" />

          <template v-if="!loading">
            <div class="legend-row">
              <div class="legend">
                <span>{{ tx("input.heat.legend.low") }}</span>
                <i class="ramp" aria-hidden="true" />
                <span>{{ tx("input.heat.legend.high") }}</span>
              </div>
              <span class="scope">{{ tx("input.heat.scope") }}</span>
            </div>
            <p v-if="!(sums?.keys ?? 0)" class="heat-empty">{{ tx("input.heat.empty") }}</p>
            <div v-if="otherKeys.length" class="other-keys">
              <span class="other-title">{{ tx("input.heat.other") }}</span>
              <div class="other-list">
                <span v-for="k in otherKeys" :key="k.vk" class="other-chip" :title="inputKeyName(k.vk)">
                  <span>{{ inputKeyName(k.vk) }}</span>
                  <strong>{{ num(k.count) }}</strong>
                </span>
              </div>
            </div>
          </template>
        </Card>

        <Card
          fill
          class="shortcut-card"
          :title="tx('input.shortcuts.title')"
          :description="tx('input.shortcuts.desc')"
          :note="loading ? undefined : tx('input.shortcuts.note')"
        >
          <div v-if="loading" class="sk-ranks" aria-hidden="true">
            <Skeleton v-for="i in 6" :key="i" :height="25" />
          </div>
          <div v-else-if="!ranking.length" class="soft-empty">
            <span class="empty-icon"><Icon name="keyboard" :size="18" :stroke="1.6" /></span>
            <strong>{{ tx("input.shortcuts.empty") }}</strong>
            <p>{{ tx("input.shortcuts.emptyHint") }}</p>
          </div>
          <ol v-else class="ranks">
            <li v-for="r in ranking" :key="r.combo" class="rank-row">
              <span class="rank-num" :class="{ top: r.rank <= 3 }">{{ r.rank }}</span>
              <div class="rank-body">
                <div class="rank-top">
                  <Kbd size="md">{{ r.combo }}</Kbd>
                  <span class="rank-count"><strong>{{ num(r.count) }}</strong><small>{{ tx("input.times") }}</small></span>
                </div>
                <div class="rank-bar" aria-hidden="true"><i :style="{ width: `${r.pct}%` }" /></div>
              </div>
            </li>
          </ol>
        </Card>
      </div>

      <div v-if="!loading" class="lower">
        <Card fill :title="tx('input.mix.title')" :description="tx('input.mix.desc')">
          <div class="click-head">
            <strong class="num">{{ num(sums?.clicks ?? 0) }}</strong>
            <span>{{ tx("input.mix.total") }}</span>
          </div>
          <div class="click-stack" aria-hidden="true">
            <i v-for="s in clickSegments" v-show="s.value > 0" :key="s.label" :style="{ flexGrow: s.value, background: s.color }" />
            <i v-if="!(sums?.clicks ?? 0)" class="stack-empty" />
          </div>
          <ul class="click-legend">
            <li v-for="s in clickSegments" :key="s.label">
              <i class="dot" :style="{ background: s.color }" aria-hidden="true" />
              <span class="name">{{ s.label }}</span>
              <strong class="tnum">{{ num(s.value) }}</strong>
              <small class="tnum">{{ s.pct }}%</small>
            </li>
          </ul>
        </Card>

        <Card fill :title="tx('input.rhythm.title')" :description="tx('input.rhythm.desc')">
          <div v-if="peak" class="rhythm-wrap">
            <div class="rhythm" role="img" :aria-label="tx('input.rhythm.aria')">
              <span v-for="(n, h) in hours" :key="h" class="hour" :title="hourTip(h)">
                <i class="bar" :class="{ empty: !n, peak: peak.hour === h }" :style="{ height: barHeight(n) }" />
              </span>
            </div>
            <div class="axis" aria-hidden="true"><span>00</span><span>06</span><span>12</span><span>18</span><span>23</span></div>
            <div class="rhythm-foot">
              <span>{{ tx("input.rhythm.peak") }}</span>
              <strong>{{ hourRange(peak.hour) }}</strong>
              <span class="peak-count">{{ tx("input.rhythm.peakValue", { n: num(peak.value) }) }}</span>
            </div>
          </div>
          <p v-else class="rhythm-empty">{{ tx("input.rhythm.empty") }}</p>
        </Card>
      </div>
    </template>
  </div>
</template>

<style scoped>
.input-page {
  width: 100%;
  max-width: var(--page-max);
  margin: 0 auto;
  padding: 12px 14px 22px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.context {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 20px;
  font-size: var(--fs-sm);
  line-height: 16px;
  color: var(--muted-foreground);
}
.privacy {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}
.privacy :deep(svg) {
  flex: none;
  opacity: 0.8;
}
.active-days {
  flex: none;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.kpis {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}
.input-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.8fr) minmax(288px, 1fr);
  /* Keep this page-local: upstream's global .bento defines six flexible rows. */
  grid-template-rows: none;
  grid-auto-rows: auto;
  gap: 10px;
  align-items: stretch;
}
.lower {
  display: grid;
  grid-template-columns: minmax(0, 1.05fr) minmax(0, 1fr);
  gap: 10px;
  align-items: stretch;
}

/* ---------------------------------------------------------- heatmap card */
.legend-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  margin-top: 10px;
  min-height: 18px;
}
.legend {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.ramp {
  display: block;
  width: 68px;
  height: 6px;
  border-radius: 999px;
  background: linear-gradient(
    90deg,
    color-mix(in oklab, var(--primary) 8%, var(--card)),
    color-mix(in oklab, var(--primary) 55%, var(--card))
  );
  border: 1px solid var(--border);
  box-sizing: border-box;
}
.scope {
  min-width: 0;
  text-align: right;
  font-size: var(--fs-sm);
  line-height: 15px;
  color: var(--muted-foreground);
}
.heat-empty {
  margin: 8px 0 0;
  text-align: center;
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.other-keys {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--border);
}
.other-title {
  flex: none;
  padding-top: 2px;
  font-size: var(--fs-sm);
  line-height: 16px;
  color: var(--muted-foreground);
}
.other-list {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 5px;
  min-width: 0;
}
.other-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 1px 6px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  background: color-mix(in oklab, var(--muted) 42%, var(--card));
  font-size: var(--fs-sm);
  line-height: 16px;
  white-space: nowrap;
}
.other-chip strong {
  font-weight: var(--fw-semibold);
  font-variant-numeric: tabular-nums;
  color: var(--foreground);
}

/* ---------------------------------------------------------- shortcut ranking */
.sk-ranks {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 1px 0 4px;
}
.ranks {
  flex: 1;
  min-height: 0;
  margin: 0;
  padding: 1px 1px 2px 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow-y: auto;
}
.rank-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  min-width: 0;
}
.rank-num {
  flex: none;
  display: grid;
  place-items: center;
  width: 19px;
  height: 19px;
  margin-top: 1px;
  border-radius: var(--radius-sm);
  background: var(--muted);
  color: var(--muted-foreground);
  font-size: 10px;
  font-weight: var(--fw-semibold);
  line-height: 1;
  font-variant-numeric: tabular-nums;
}
.rank-num.top {
  color: var(--primary);
  background: color-mix(in oklab, var(--primary) 11%, var(--card));
}
.rank-body {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.rank-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}
.rank-top :deep(.ui-kbd-group) {
  min-width: 0;
  flex-wrap: wrap;
  row-gap: 2px;
}
.rank-count {
  flex: none;
  display: inline-flex;
  align-items: baseline;
  gap: 3px;
  white-space: nowrap;
  color: var(--muted-foreground);
  font-size: var(--fs-sm);
  line-height: 16px;
}
.rank-count strong {
  color: var(--foreground);
  font-size: var(--fs-base);
  font-weight: var(--fw-semibold);
  font-variant-numeric: tabular-nums;
}
.rank-bar {
  height: 3px;
  border-radius: 999px;
  overflow: hidden;
  background: var(--muted);
}
.rank-bar i {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: color-mix(in oklab, var(--primary) 78%, var(--card));
  transition: width var(--dur-2) ease;
}
.soft-empty {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 22px 12px 30px;
  text-align: center;
  color: var(--muted-foreground);
}
.empty-icon {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  margin-bottom: 2px;
  border-radius: var(--radius-tile);
  background: var(--muted);
}
.soft-empty strong {
  font-size: var(--fs-base);
  font-weight: var(--fw-semibold);
  color: var(--foreground);
}
.soft-empty p {
  max-width: 226px;
  margin: 0;
  font-size: var(--fs-sm);
  line-height: 1.55;
}

/* ---------------------------------------------------------- click breakdown */
.click-head {
  display: flex;
  align-items: baseline;
  gap: 6px;
  line-height: 1;
}
.click-head strong {
  font-size: 24px;
  font-weight: var(--fw-bold);
  letter-spacing: -0.02em;
  color: var(--foreground);
}
.click-head span {
  font-size: var(--fs-sm);
  color: var(--muted-foreground);
}
.click-stack {
  display: flex;
  gap: 2px;
  height: 10px;
  margin-top: 11px;
  border-radius: 999px;
  overflow: hidden;
  background: var(--muted);
}
.click-stack i {
  display: block;
  flex: 1 1 0;
  min-width: 2px;
  height: 100%;
}
.click-stack .stack-empty {
  background: transparent;
}
.click-legend {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 9px 18px;
  margin: 11px 0 0;
  padding: 0;
  list-style: none;
}
.click-legend li {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto auto;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: var(--fs-sm);
  line-height: 16px;
}
.click-legend .dot {
  display: block;
  width: 7px;
  height: 7px;
  border-radius: 2px;
}
.click-legend .name {
  color: var(--muted-foreground);
  white-space: nowrap;
}
.click-legend strong {
  font-size: var(--fs-base);
  font-weight: var(--fw-semibold);
  color: var(--foreground);
  white-space: nowrap;
}
.click-legend small {
  min-width: 30px;
  text-align: right;
  color: var(--muted-foreground);
  font-size: 10px;
}

/* ---------------------------------------------------------- hour rhythm */
.rhythm-wrap {
  min-width: 0;
}
.rhythm {
  display: flex;
  align-items: flex-end;
  gap: 3px;
  height: 88px;
  padding-top: 4px;
  box-sizing: border-box;
}
.hour {
  flex: 1 1 0;
  min-width: 0;
  height: 100%;
  display: flex;
  align-items: flex-end;
  justify-content: center;
}
.bar {
  display: block;
  width: 100%;
  max-width: 11px;
  border-radius: 3px 3px 1px 1px;
  background: color-mix(in oklab, var(--primary) 58%, var(--card));
  transition: height var(--dur-2) var(--ease-out), background-color var(--dur-1);
}
.bar.empty {
  min-height: 2px;
  background: var(--muted);
}
.bar.peak {
  background: var(--primary);
}
.hour:hover .bar:not(.empty) {
  background: color-mix(in oklab, var(--primary) 82%, var(--card));
}
.axis {
  display: flex;
  justify-content: space-between;
  margin-top: 5px;
  font-size: 10px;
  line-height: 12px;
  color: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
.rhythm-foot {
  display: flex;
  align-items: baseline;
  gap: 6px;
  margin-top: 10px;
  padding-top: 9px;
  border-top: 1px solid var(--border);
  font-size: var(--fs-sm);
  line-height: 16px;
  color: var(--muted-foreground);
}
.rhythm-foot strong {
  color: var(--foreground);
  font-weight: var(--fw-semibold);
  font-variant-numeric: tabular-nums;
}
.peak-count {
  margin-left: auto;
  padding-left: 8px;
  white-space: nowrap;
  color: var(--primary);
  font-weight: var(--fw-medium);
  font-variant-numeric: tabular-nums;
}
.rhythm-empty {
  min-height: 122px;
  margin: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  text-align: center;
  font-size: var(--fs-sm);
  line-height: 1.6;
  color: var(--muted-foreground);
}

/* ---------------------------------------------------------- error state */
.error-card {
  min-height: 300px;
  margin: 14px 0;
  padding: 32px 20px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border: 1px solid var(--card-border);
  border-radius: var(--radius-tile);
  background: var(--card);
  box-shadow: var(--shadow-card);
  text-align: center;
}
.error-icon {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  margin-bottom: 3px;
  border-radius: var(--radius-tile);
  background: color-mix(in oklab, var(--chart-3) 10%, var(--card));
  color: var(--chart-3);
}
.error-card strong {
  font-size: var(--fs-kpi);
  font-weight: var(--fw-semibold);
  color: var(--foreground);
}
.error-card p {
  margin: 0;
  max-width: 360px;
  font-size: var(--fs-sm);
  line-height: 1.55;
  color: var(--muted-foreground);
}
.retry {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  margin-top: 8px;
  padding: 5px 11px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--card);
  color: var(--foreground);
  font: inherit;
  font-size: var(--fs-base);
  cursor: pointer;
  transition: background-color var(--dur-1), border-color var(--dur-1);
}
.retry:hover {
  border-color: var(--primary);
  background: color-mix(in oklab, var(--primary) 6%, var(--card));
}

/* ---------------------------------------------------------- responsive */
@media (max-width: 1180px) {
  .bento {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (max-width: 900px) {
  .kpis {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .lower {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (max-width: 560px) {
  .input-page {
    padding: 10px 10px 18px;
  }
  .kpis {
    grid-template-columns: minmax(0, 1fr);
  }
  .context {
    align-items: flex-start;
    flex-direction: column;
    gap: 3px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .bar,
  .rank-bar i,
  .retry {
    transition: none;
  }
}
</style>
