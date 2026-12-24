<script module lang="ts">
  // Drawn on a grid of 24, with lines only.
  const PATHS = {
    menu: 'M4 6h16M4 12h16M4 18h16',
    folder: 'M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2.5 3h8A1.5 1.5 0 0 1 21 9.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z',
    refresh: 'M20 11.5A8 8 0 1 0 18 17.3M20.5 5.5v6h-6',
    legend: 'M4 5h3v3H4zM4 10.5h3v3H4zM4 16h3v3H4zM11 6.5h9M11 12h9M11 17.5h9',
    info: 'M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18M12 11v5.5M12 7.5v.01',
    search: 'M10.5 4a6.5 6.5 0 1 0 0 13a6.5 6.5 0 0 0 0-13M15.5 15.5L20.5 20.5',
    close: 'M6 6l12 12M18 6L6 18',
    alert: 'M12 4L2.8 20h18.4zM12 10v4.5M12 17v.01',
    star: 'M12 3.2l2.7 5.6 6.1.8-4.5 4.2 1.1 6.1-5.4-3-5.4 3 1.1-6.1-4.5-4.2 6.1-.8z',
    signed: 'M12 3l7.5 2.8v5.4c0 4.6-3.1 8-7.5 9.8-4.4-1.8-7.5-5.2-7.5-9.8V5.8zM8.5 11.8l2.5 2.5 4.5-4.8',
    timestamped: 'M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18M12 7.5V12l3.2 2',
    mail: 'M3.5 5.5h17v13h-17zM3.5 7l8.5 6.5L20.5 7',
    message: 'M3.5 10L12 3.5l8.5 6.5v10h-17zM3.5 10l8.5 5.5 8.5-5.5',
    batch: 'M12 3.5l9 4.5-9 4.5L3 8zM3.5 12.3l8.5 4.2 8.5-4.2M3.5 16.3l8.5 4.2 8.5-4.2',
    attachment: 'M19.5 11.5l-7.8 7.8a4.6 4.6 0 0 1-6.5-6.5l8.2-8.2a3.1 3.1 0 0 1 4.4 4.4l-8.2 8.2a1.6 1.6 0 0 1-2.2-2.2l7.4-7.4',
    trash: 'M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13M10 10.5v6M14 10.5v6',
    print: 'M7 9V4h10v5M7 17H4.5V9h15v8H17M7 14h10v6H7z',
    export: 'M12 15V4M7.5 8.5L12 4l4.5 4.5M5 14v5.5h14V14',
    download: 'M12 4v11M7.5 10.5L12 15l4.5-4.5M5 14v5.5h14V14',
    stop: 'M6.5 6.5h11v11h-11z',
    check: 'M5 12.5l4.5 4.5L19 7.5',
    invoice: 'M6 3h12v18l-3-1.8-3 1.8-3-1.8L6 21zM9 8h6M9 12h6',
  };

  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  // Only a drawing: what it means is said by whoever uses it.
  type Props = { name: IconName; filled?: boolean; class?: string };
  let { name, filled = false, class: size = 'size-4' }: Props = $props();
</script>

<svg
  class="{size} shrink-0"
  viewBox="0 0 24 24"
  fill={filled ? 'currentColor' : 'none'}
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  data-icon={name}
>
  <path d={PATHS[name]} />
</svg>
