<script setup lang="ts">
// The side bar of 极简: the four pages of Tai 1.x and 设置 at the bottom.
import { computed } from "vue";
import { useRoute } from "vue-router";
import { t, type Key } from "../i18n";
import { updateNews } from "../lib/update";
import Icon from "../components/Icon.vue";

const route = useRoute();
const nav: { to: string; label: Key; icon: string; also?: string[] }[] = [
  { to: "/", label: "nav.overview", icon: "home" },
  { to: "/stats", label: "nav.stats", icon: "bar-chart" },
  { to: "/data", label: "nav.data", icon: "list", also: ["/app/", "/site/"] },
  { to: "/categories", label: "nav.categories", icon: "layers", also: ["/categories/"] },
  { to: "/input", label: "nav.input", icon: "keyboard" },
  { to: "/settings", label: "nav.settings", icon: "settings" },
];
const active = computed(() => nav.find((n) => route.path === n.to || n.also?.some((p) => route.path.startsWith(p)))?.to);
</script>

<template>
  <nav class="side">
    <router-link
      v-for="n in nav"
      :key="n.to"
      :to="n.to"
      class="it"
      :class="{ on: n.to === active }"
      :aria-current="n.to === active ? 'page' : undefined"
      :title="n.to === '/settings' && updateNews ? t('top.update', { v: updateNews.version }) : undefined"
      draggable="false"
    >
      <Icon :name="n.icon" :size="18" />
      <span class="truncate">{{ t(n.label) }}</span>
      <i v-if="n.to === '/settings' && updateNews" class="new" />
    </router-link>
  </nav>
</template>

<style scoped>
.side {
  flex: none;
  width: 72px;
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 6px;
  border-right: 1px solid var(--border);
}
.it {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  height: 54px;
  padding: 0 2px;
  border-radius: 8px;
  font-size: 11px;
  line-height: 15px;
  color: var(--muted-foreground);
  text-decoration: none;
  transition: background var(--dur-1), color var(--dur-1);
  -webkit-user-drag: none;
}
.it span {
  max-width: 100%;
}
.it:last-child {
  margin-top: auto;
}
.it:hover {
  color: var(--foreground);
  background: var(--hover);
  text-decoration: none;
}
.it.on {
  color: var(--foreground);
  background: var(--hover-strong);
  font-weight: var(--fw-medium);
}
.it:focus-visible {
  outline-offset: -2px;
}
/* a newer version is out */
.new {
  position: absolute;
  top: 9px;
  right: 19px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--primary);
}
</style>
