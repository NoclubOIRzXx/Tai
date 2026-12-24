<script setup lang="ts">
// A full-size heatmap drawn from counters, not a physical-key-stream recorder. Each
// keycap shows the number of presses in the selected period. Colour intensity is
// relative to the busiest key on this board; zero-count keys stay quiet.
import { computed } from "vue";
import { INPUT_ARROW_ROWS, INPUT_KEY_ROWS, INPUT_NAV_ROWS, INPUT_NUMPAD_KEYS, type InputKeyDef } from "../../lib/inputKeys";
import { num } from "../../i18n/fmt";

const props = defineProps<{ keys: { vk: number; count: number }[] }>();

const counts = computed(() => new Map(props.keys.map((k) => [k.vk, k.count])));
const max = computed(() => Math.max(1, ...props.keys.map((k) => k.count)));
const rows = [INPUT_KEY_ROWS[0], INPUT_KEY_ROWS[1], INPUT_KEY_ROWS[2], INPUT_KEY_ROWS[3], INPUT_KEY_ROWS[4], INPUT_KEY_ROWS[5]];

function count(k: InputKeyDef): number {
  return counts.value.get(k.vk) ?? 0;
}
function heat(k: InputKeyDef): number {
  const n = count(k);
  // A mild power curve keeps rarely used keys distinguishable without making
  // the board a flat wash of accent colour.
  return n ? Math.pow(n / max.value, 0.72) : 0;
}
function width(k: InputKeyDef): string {
  return `calc(var(--u) * ${k.w ?? 1} + var(--gap) * ${(k.w ?? 1) - 1})`;
}
function title(k: InputKeyDef): string {
  return `${k.name ?? k.label} · ${num(count(k))}`;
}
function compact(n: number): string {
  if (n >= 100000) return `${Math.round(n / 1000)}k`;
  if (n >= 10000) return `${(n / 1000).toFixed(1)}k`;
  return n.toLocaleString("en-US");
}
</script>

<template>
  <div class="heat-scroll">
    <div class="keyboard" role="group">
      <div class="main">
        <div v-for="(row, ri) in rows" :key="ri" class="krow">
          <template v-for="k in row" :key="k.vk">
            <i v-if="k.before" class="space" :style="{ width: `calc(var(--u) * ${k.before})` }" aria-hidden="true" />
            <div
              class="key"
              :class="{ used: count(k) > 0, mod: k.w && k.w > 1 }"
              :style="{ width: width(k), '--heat': heat(k) }"
              :title="title(k)"
              :aria-label="title(k)"
              role="img"
            >
              <span class="cap">{{ k.label }}</span>
              <span v-if="count(k)" class="cnt tnum">{{ compact(count(k)) }}</span>
            </div>
          </template>
        </div>
      </div>
      <div class="nav">
        <template v-for="(row, ri) in INPUT_NAV_ROWS" :key="`nav-${ri}`">
          <div v-for="k in row" :key="k.vk" class="key" :class="{ used: count(k) > 0 }" :style="{ '--heat': heat(k) }" :title="title(k)" role="img">
            <span class="cap">{{ k.label }}</span>
            <span v-if="count(k)" class="cnt tnum">{{ compact(count(k)) }}</span>
          </div>
        </template>
        <i class="rowgap" aria-hidden="true" />
        <span class="arrowslot" aria-hidden="true" />
        <div v-for="k in INPUT_ARROW_ROWS[0]" :key="k.vk" class="key arrow" :class="{ used: count(k) > 0 }" :style="{ '--heat': heat(k) }" :title="title(k)" role="img">
          <span class="cap">{{ k.label }}</span>
          <span v-if="count(k)" class="cnt tnum">{{ compact(count(k)) }}</span>
        </div>
        <span class="arrowslot" aria-hidden="true" />
        <div v-for="k in INPUT_ARROW_ROWS[1]" :key="k.vk" class="key arrow" :class="{ used: count(k) > 0 }" :style="{ '--heat': heat(k) }" :title="title(k)" role="img">
          <span class="cap">{{ k.label }}</span>
          <span v-if="count(k)" class="cnt tnum">{{ compact(count(k)) }}</span>
        </div>
      </div>
      <div class="numpad" role="group">
        <div
          v-for="k in INPUT_NUMPAD_KEYS"
          :key="k.vk"
          class="key num-key"
          :class="{ used: count(k) > 0, mod: k.label.length > 1 }"
          :style="{
            gridRow: `${k.row} / span ${k.h ?? 1}`,
            gridColumn: `${k.col} / span ${k.w ?? 1}`,
            '--heat': heat(k),
          }"
          :title="title(k)"
          :aria-label="title(k)"
          role="img"
        >
          <span class="cap">{{ k.label }}</span>
          <span v-if="count(k)" class="cnt tnum">{{ compact(count(k)) }}</span>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.heat-scroll {
  width: 100%;
  overflow-x: auto;
  padding-bottom: 2px;
}
.keyboard {
  container-type: inline-size;
  --gap: 4px;
  /* Main 15u + nav 3u + numpad 4u; 19 internal gaps and two 12px clusters gaps. */
  --u: calc((100cqw - 19 * var(--gap) - 24px) / 22);
  min-width: 980px;
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 12px;
  box-sizing: border-box;
  border-radius: var(--radius-tile);
  background: color-mix(in oklab, var(--muted) 55%, var(--card));
  border: 1px solid var(--border);
}
.main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--gap);
}
.krow {
  display: flex;
  gap: var(--gap);
  align-items: stretch;
}
.space {
  flex: none;
  height: calc(var(--u) * 0.86);
}
.key {
  --heat: 0;
  flex: none;
  min-width: 0;
  height: calc(var(--u) * 0.86);
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 1px;
  padding: 0 1px;
  border-radius: calc(var(--radius-sm) + 1px);
  border: 1px solid color-mix(in oklab, var(--border) 76%, var(--card));
  background: var(--muted);
  color: var(--muted-foreground);
  overflow: hidden;
  user-select: none;
  transition: background-color 140ms ease, border-color 140ms ease, transform 140ms ease;
}
.key.used {
  background: color-mix(in oklab, var(--primary) calc(var(--heat) * 48% + 7%), var(--card));
  border-color: color-mix(in oklab, var(--primary) calc(var(--heat) * 48% + 8%), var(--border));
  color: var(--foreground);
}
.key:hover {
  border-color: var(--primary);
  transform: translateY(-1px);
}
.cap {
  max-width: 100%;
  overflow: hidden;
  text-overflow: clip;
  white-space: nowrap;
  font-size: clamp(9px, calc(var(--u) * 0.255), 12px);
  font-weight: var(--fw-medium, 500);
  line-height: 1.05;
  letter-spacing: 0;
}
.key.mod .cap {
  font-size: clamp(8px, calc(var(--u) * 0.225), 10.5px);
}
.cnt {
  font-size: clamp(7.5px, calc(var(--u) * 0.2), 10px);
  line-height: 1.05;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.key.used .cnt {
  color: color-mix(in oklab, var(--foreground) 72%, transparent);
}
.nav {
  flex: none;
  width: calc(var(--u) * 3 + var(--gap) * 2);
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: var(--gap);
}
.rowgap {
  display: block;
  grid-column: 1 / -1;
  height: calc(var(--u) * 0.86);
}
.arrowslot {
  display: block;
}
.key.arrow .cap {
  font-size: clamp(10px, calc(var(--u) * 0.31), 14px);
}
.numpad {
  flex: none;
  align-self: flex-start;
  width: calc(var(--u) * 4 + var(--gap) * 3);
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  grid-template-rows: repeat(5, calc(var(--u) * 0.86));
  gap: var(--gap);
}
.numpad .key {
  width: auto;
  height: auto;
}
@media (prefers-reduced-motion: reduce) {
  .key {
    transition: none;
  }
  .key:hover {
    transform: none;
  }
}
</style>
