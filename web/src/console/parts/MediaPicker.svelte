<script lang="ts">
import { adminApi } from "@utils/api-client";
import { untrack } from "svelte";
import type { MediaItem } from "@/types/api";
import { IMAGE_TYPES } from "../labels";
import { Notice } from "../notice.svelte";
import Dialog from "./Dialog.svelte";

let {
	open = $bindable(),
	onpick,
}: { open: boolean; onpick: (url: string) => void } = $props();

const notice = new Notice();
let items: MediaItem[] = $state([]);
let cursor: string | null = $state(null);
let keepSize = $state(true);

function load() {
	return notice.run(async () => {
		const page = await adminApi.media(cursor);
		items.push(...page.items);
		cursor = page.nextCursor;
	});
}

$effect(() => {
	if (!open) return;
	// Loading reads and changes the list, which must not start this again.
	untrack(() => {
		items = [];
		cursor = null;
		load();
	});
});

function pick(url: string) {
	open = false;
	onpick(url);
}

function upload(event: Event & { currentTarget: HTMLInputElement }) {
	const input = event.currentTarget;
	const file = input.files?.[0];
	if (!file) return;
	notice.run(async () => {
		const { media } = await adminApi.upload(file, keepSize);
		pick(media.url);
	});
	input.value = "";
}
</script>

<Dialog title="选择图片" bind:open wide>
    <div class="flex flex-wrap items-center gap-4 mb-4">
        <label class="button">
            {notice.busy ? "请稍等…" : "上传新图片"}
            <input type="file" accept={IMAGE_TYPES} class="sr-only" disabled={notice.busy} onchange={upload}>
        </label>
        <label class="flex items-center gap-2"><input type="checkbox" bind:checked={keepSize}> 保留原始尺寸</label>
        <span role="alert" class="text-red-600 dark:text-red-400">{notice.text}</span>
    </div>
    <div class="grid grid-cols-2 sm:grid-cols-4 gap-3">
        {#each items as item (item.id)}
            <button type="button" class="rounded-xl overflow-hidden bg-[var(--btn-regular-bg)] active:scale-95 transition" onclick={() => pick(item.url)}>
                <img src={item.url} alt={`${item.width} × ${item.height}`} loading="lazy" class="w-full aspect-square object-cover">
            </button>
        {/each}
    </div>
    {#if items.length === 0 && !notice.busy}<p class="text-50">还没有上传过图片。</p>{/if}
    {#if cursor}<button type="button" class="button mt-4" disabled={notice.busy} onclick={load}>更多</button>{/if}
</Dialog>
