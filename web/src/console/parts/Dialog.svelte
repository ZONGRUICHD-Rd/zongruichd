<script lang="ts">
import Icon from "@iconify/svelte";
import type { Snippet } from "svelte";

let {
	title,
	open = $bindable(),
	wide = false,
	children,
}: {
	title: string;
	open: boolean;
	wide?: boolean;
	children: Snippet;
} = $props();
let dialog: HTMLDialogElement;

$effect(() => {
	if (open) dialog.showModal();
	else dialog.close();
});
</script>

<dialog bind:this={dialog} onclose={() => { open = false; }} aria-label={title}
        class="m-auto w-[calc(100%-2rem)] {wide ? 'max-w-4xl' : 'max-w-lg'} max-h-[85vh] overflow-y-auto rounded-[var(--radius-large)] bg-[var(--float-panel-bg)] p-6 text-75 backdrop:bg-black/50">
    <div class="flex items-center justify-between mb-4">
        <h2 class="title-mark">{title}</h2>
        <button type="button" aria-label="关闭" class="btn-plain rounded-lg h-9 w-9 active:scale-90" onclick={() => { open = false; }}>
            <Icon icon="material-symbols:close-rounded" class="text-xl"></Icon>
        </button>
    </div>
    {#if open}{@render children()}{/if}
</dialog>
