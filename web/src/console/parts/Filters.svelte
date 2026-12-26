<script lang="ts">
import { STATUS } from "../labels";

let {
	options,
	value,
	onpick,
}: { options: string[]; value: string; onpick: (value: string) => void } =
	$props();
</script>

<div class="card-base p-2 flex flex-wrap gap-1" role="group" aria-label="按状态筛选">
    {#each ["", ...options] as option (option)}
        <button type="button" aria-pressed={value === option} onclick={() => onpick(option)}
                class="btn-plain h-9 px-4 rounded-lg font-medium aria-pressed:bg-[var(--btn-plain-bg-hover)] aria-pressed:text-[var(--primary)]">
            {option ? STATUS[option] : "全部"}
        </button>
    {/each}
</div>
