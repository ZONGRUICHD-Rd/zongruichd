<script lang="ts">
import { STATUS } from "../labels";

let { status }: { status: string } = $props();
const strong = $derived(status === "published" || status === "visible");
</script>

<span class="shrink-0 px-2 py-0.5 rounded-md text-sm font-medium {strong ? 'bg-[var(--btn-regular-bg)] text-[var(--btn-content)]' : 'bg-black/5 dark:bg-white/10 text-50'}">{STATUS[status] ?? status}</span>
