<script lang="ts" generics="T">
import Icon from "@iconify/svelte";
import type { Snippet } from "svelte";

let {
	items = $bindable(),
	max,
	add,
	blank,
	row,
	onchange,
	fixed = false,
}: {
	items: T[];
	max: number;
	add: string;
	blank: () => T;
	row: Snippet<[T]>;
	onchange: () => void;
	/** Only the rows can be edited, not the list. */
	fixed?: boolean;
} = $props();

function move(index: number, by: number) {
	const [item] = items.splice(index, 1);
	items.splice(index + by, 0, item);
	onchange();
}

function remove(index: number) {
	items.splice(index, 1);
	onchange();
}

function append() {
	items.push(blank());
	onchange();
}
</script>

<ol class="flex flex-col gap-3">
    {#each items as item, index (item)}
        <li class="flex gap-2 rounded-xl border border-[var(--line)] p-4">
            <div class="grow min-w-0">{@render row(item)}</div>
            {#if !fixed}<div class="flex flex-col">
                <button type="button" aria-label="上移" disabled={index === 0} class="btn-plain h-8 w-8 rounded-lg disabled:opacity-30" onclick={() => move(index, -1)}><Icon icon="material-symbols:keyboard-arrow-up-rounded" class="text-xl"></Icon></button>
                <button type="button" aria-label="下移" disabled={index === items.length - 1} class="btn-plain h-8 w-8 rounded-lg disabled:opacity-30" onclick={() => move(index, 1)}><Icon icon="material-symbols:keyboard-arrow-down-rounded" class="text-xl"></Icon></button>
                <button type="button" aria-label="删除" class="btn-plain h-8 w-8 rounded-lg" onclick={() => remove(index)}><Icon icon="material-symbols:close-rounded" class="text-xl"></Icon></button>
            </div>{/if}
        </li>
    {/each}
</ol>
{#if !fixed && items.length < max}<button type="button" class="button mt-3" onclick={append}>{add}</button>{/if}
