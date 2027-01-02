<script setup lang="ts">
import { computed } from "vue";

const props = defineProps<{ name: string; size?: number | string; filled?: boolean }>();

const icons: Record<string, string> = {
  crop: '<path d="M6 3v15h15M3 6h15v15"/>',
  rectangle: '<rect x="4" y="4" width="16" height="16" rx="1"/>',
  ellipse: '<ellipse cx="12" cy="12" rx="9" ry="7"/>',
  arrow: '<path d="M4 20 20 4m-9 0h9v9"/>',
  brush: '<path d="m14 4 6 6L9 21l-6-6L14 4ZM4 20l-1 1"/>',
  text: '<path d="M4 5V3h16v2M12 3v18m-4 0h8"/>',
  mosaic: '<path d="M3 3h5v5H3zm13 0h5v5h-5zM9 9h6v6H9zm-6 7h5v5H3zm13 0h5v5h-5z"/>',
  undo: '<path d="M9 5 4 10l5 5M4 10h10a6 6 0 0 1 0 12"/>',
  redo: '<path d="m15 5 5 5-5 5m5-5H10a6 6 0 0 0 0 12"/>',
  pin: '<path d="m15 3 6 6-3 1-5 5v4l-3-3-5 5 5-5-3-3h4l5-5-1-3Z"/>',
  more: '<path d="M5 12h.01M12 12h.01M19 12h.01"/>',
  github: '<path fill="currentColor" stroke="none" d="M12 .3a12 12 0 0 0-3.79 23.39c.6.11.82-.26.82-.58v-2.24c-3.34.72-4.04-1.42-4.04-1.42-.55-1.39-1.34-1.76-1.34-1.76-1.09-.75.08-.73.08-.73 1.21.09 1.84 1.24 1.84 1.24 1.07 1.84 2.81 1.31 3.5 1 .11-.78.42-1.31.76-1.61-2.67-.3-5.47-1.33-5.47-5.93 0-1.31.47-2.38 1.24-3.22-.12-.3-.54-1.52.12-3.18 0 0 1.01-.32 3.3 1.23a11.5 11.5 0 0 1 6 0c2.29-1.55 3.3-1.23 3.3-1.23.66 1.66.24 2.88.12 3.18.77.84 1.24 1.91 1.24 3.22 0 4.61-2.81 5.62-5.48 5.92.43.37.81 1.1.81 2.22v3.31c0 .32.22.7.83.58A12 12 0 0 0 12 .3Z"/>',
  image:
    '<rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="8.5" cy="8.5" r="1.6"/><path d="M21 15l-4.5-4.5L6 21"/>',
  film:
    '<rect x="3" y="3" width="18" height="18" rx="2.5"/><path d="M7.5 3v18M16.5 3v18M3 8h4.5M3 12h4.5M3 16h4.5M16.5 8H21M16.5 12H21M16.5 16H21"/>',
  wifi:
    '<path d="M5 12.55a11 11 0 0 1 14.08 0"/><path d="M1.6 9a16 16 0 0 1 20.8 0"/><path d="M8.53 16.11a6 6 0 0 1 6.95 0"/><circle cx="12" cy="20" r="1.1" fill="currentColor" stroke="none"/>',
  sliders:
    '<path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1.5 14h5M9.5 8h5M17.5 16h5"/>',
  transfer: '<path d="M4 8h16m-4-4 4 4-4 4M20 16H4m4-4-4 4 4 4"/>',
  phone: '<rect x="6" y="2.5" width="12" height="19" rx="2.5"/><path d="M11 18.5h2"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="M21 21l-4.3-4.3"/>',
  folder:
    '<path d="M3 7.5A2.5 2.5 0 0 1 5.5 5h3.6l2 2h7.4A2.5 2.5 0 0 1 21 9.5v7A2.5 2.5 0 0 1 18.5 19h-13A2.5 2.5 0 0 1 3 16.5z"/>',
  "chevron-left": '<path d="M15 18l-6-6 6-6"/>',
  "chevron-right": '<path d="M9 18l6-6-6-6"/>',
  "chevron-down": '<path d="M6 9l6 6 6-6"/>',
  x: '<path d="M18 6L6 18M6 6l12 12"/>',
  minimize: '<path d="M5 12h14"/>',
  maximize: '<rect x="5" y="5" width="14" height="14" rx="2"/>',
  restore:
    '<rect x="4" y="8" width="12" height="12" rx="2"/><path d="M8 8V6a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7.8h.01"/>',
  "list-video": '<path d="M3 5h18M3 12h9M3 19h9M16 10l6 4.5-6 4.5z"/>',
  palette:
    '<path d="M12 3a9 9 0 1 0 0 18h1.4a2.4 2.4 0 0 0 0-4.8H12a2 2 0 0 1 0-4h4.6A4.4 4.4 0 0 0 12 3z"/><circle cx="7.8" cy="11.5" r="1" fill="currentColor" stroke="none"/><circle cx="9.8" cy="7.8" r="1" fill="currentColor" stroke="none"/><circle cx="14.2" cy="7.6" r="1" fill="currentColor" stroke="none"/>',
  pipette:
    '<path d="M19.5 3.5l1 1-7.8 7.8-1-1z"/><path d="M9.7 13.3L4 19v2h2l5.7-5.7"/><path d="M13.8 8.2l2 2"/><path d="M11.7 11.3l1 1"/>',
  play: '<path d="M7.5 4.8l11.5 7.2-11.5 7.2z" fill="currentColor" stroke="none"/>',
  pause:
    '<rect x="6" y="4.5" width="4" height="15" rx="1.2" fill="currentColor" stroke="none"/><rect x="14" y="4.5" width="4" height="15" rx="1.2" fill="currentColor" stroke="none"/>',
  volume:
    '<path d="M11 5L6.5 9H3v6h3.5L11 19z"/><path d="M15.2 8.6a4.8 4.8 0 0 1 0 6.8"/><path d="M18.2 5.6a9 9 0 0 1 0 12.8"/>',
  "volume-x": '<path d="M11 5L6.5 9H3v6h3.5L11 19z"/><path d="M16 9.5l5 5M21 9.5l-5 5"/>',
  fullscreen:
    '<path d="M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3"/>',
  copy: '<rect x="9" y="9" width="11" height="11" rx="2.5"/><path d="M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5"/>',
  trash: '<path d="M3 6h18M8 6V4h8v2M18.5 6l-1 14h-11l-1-14M10 11v6M14 11v6"/>',
  refresh: '<path d="M20.5 12a8.5 8.5 0 1 1-2.5-6"/><path d="M20.5 3.5V9h-5.5"/>',
  star: '<path d="M12 3.2l2.7 5.5 6.1.9-4.4 4.3 1 6.1L12 17.1l-5.4 2.9 1-6.1L3.2 9.6l6.1-.9z"/>',
  check: '<path d="M20 6L9 17l-5-5"/>',
  subtitles:
    '<rect x="3" y="5" width="18" height="14" rx="2.5"/><path d="M7 15h4M13 15h4M7 11h2M11 11h2M15 11h2"/>',
  speed: '<path d="M12 14l4.2-4.2"/><circle cx="12" cy="14" r="1.2" fill="currentColor" stroke="none"/><path d="M3.6 17.5a9 9 0 1 1 16.8 0"/>',
  "arrow-left": '<path d="M19 12H5M11 18l-6-6 6-6"/>',
  qr: '<rect x="3" y="3" width="7" height="7" rx="1.2"/><rect x="14" y="3" width="7" height="7" rx="1.2"/><rect x="3" y="14" width="7" height="7" rx="1.2"/><path d="M14 14h3v3h-3zM20.5 14v.01M14 20.5v.01M20.5 20.5v.01M20.5 17.2v.01M17.2 20.5v.01"/>',
  lock: '<rect x="5" y="11" width="14" height="10" rx="2.5"/><path d="M8 11V7.5a4 4 0 0 1 8 0V11"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4.5 21a7.5 7.5 0 0 1 15 0"/>',
  external: '<path d="M14 4h6v6M20 4l-9 9M10 6H6a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-4"/>',
  monitor:
    '<rect x="3" y="4" width="18" height="12.5" rx="2.5"/><path d="M8.5 20.5h7M12 16.5v4"/>',
  "hard-drive":
    '<rect x="3" y="5" width="18" height="14" rx="3"/><path d="M3 12h18M7 16h.01M11 16h.01"/>',
  edit: '<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L8 18l-4 1 1-4z"/>',
  eye: '<path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7-10-7-10-7z"/><circle cx="12" cy="12" r="3"/>',
  compare:
    '<path d="M12 3v18"/><path d="M7 8H4a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h3"/><path d="M17 8h3a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-3"/>',
  download: '<path d="M12 3v12M7 10l5 5 5-5M4 21h16"/>',
  logo: '<circle cx="12" cy="12" r="7.2"/><path d="M8.6 12.2l5.6-2.6" stroke-width="2.2"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2.2M12 19.8V22M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M2 12h2.2M19.8 12H22M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6"/>',
  moon: '<path d="M20.5 14.4A8.6 8.6 0 0 1 9.6 3.5a8.6 8.6 0 1 0 10.9 10.9z"/>',
  sort: '<path d="M7 4v16M7 4L3.5 7.5M7 4l3.5 3.5M17 20V4M17 20l-3.5-3.5M17 20l3.5-3.5"/>',
  power: '<path d="M12 3v9"/><path d="M6.3 6.8a8 8 0 1 0 11.4 0"/>',
};

const inner = computed(() => icons[props.name] ?? "");
const fillMode = computed(() => (props.filled && props.name === "star" ? "currentColor" : "none"));
</script>

<template>
  <svg
    :width="size ?? 18"
    :height="size ?? 18"
    viewBox="0 0 24 24"
    :fill="fillMode"
    stroke="currentColor"
    stroke-width="1.8"
    stroke-linecap="round"
    stroke-linejoin="round"
    v-html="inner"
  />
</template>
