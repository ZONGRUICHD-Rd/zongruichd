<script lang="ts">
import { STATUS } from "../labels";

let { status }: { status: string } = $props();
const strong = $derived(status === "published" || status === "visible");
</script>

<span class="shrink-0 px-2 py-0.5 rounded-md text-sm font-medium {strong ? 'bg-[var(--accent-wash)] text-[var(--ink)]' : 'bg-[var(--bg-sunk)] text-50'}">{STATUS[status] ?? status}</span>
