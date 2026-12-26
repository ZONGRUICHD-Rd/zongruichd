<script lang="ts">
import { adminApi } from "@utils/api-client";
import { formatDate } from "@utils/date-utils";
import type { MediaItem } from "@/types/api";
import { formatBytes, IMAGE_TYPES } from "../labels";
import { Notice } from "../notice.svelte";
import PageHead from "../parts/PageHead.svelte";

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
load();

function upload(event: Event & { currentTarget: HTMLInputElement }) {
	const input = event.currentTarget;
	const chosen = [...(input.files ?? [])];
	input.value = "";
	notice.run(async () => {
		for (const file of chosen) {
			const { media } = await adminApi.upload(file, keepSize);
			items = [media, ...items.filter((item) => item.id !== media.id)];
		}
		return `已上传 ${chosen.length} 张。`;
	});
}

function copy(url: string) {
	notice.run(async () => {
		await navigator.clipboard.writeText(url);
		return "图片地址已复制。";
	});
}

function remove(item: MediaItem) {
	if (!confirm("删除这张图片？删除后不能恢复。")) return;
	notice.run(async () => {
		await adminApi.deleteMedia(item.id);
		items = items.filter((other) => other.id !== item.id);
		return "已删除。";
	});
}
</script>

<PageHead title="媒体库" {notice}>
    <label class="flex items-center gap-2 text-sm text-75 mr-2"><input type="checkbox" bind:checked={keepSize}> 保留原始尺寸</label>
    <label class="button-solid">{notice.busy ? "请稍等…" : "上传图片"}
        <input type="file" accept={IMAGE_TYPES} multiple class="sr-only" disabled={notice.busy} onchange={upload}>
    </label>
</PageHead>
<ul class="grid grid-cols-2 md:grid-cols-3 xl:grid-cols-4 gap-4">
    {#each items as item (item.id)}
        <li class="card-base">
            <img src={item.url} alt="" loading="lazy" class="w-full aspect-square object-cover">
            <div class="p-3 text-sm">
                <p class="text-50">{item.width} × {item.height}，{formatBytes(item.size)}<br>{formatDate(item.createdAt)}</p>
                <div class="flex gap-3 mt-2">
                    <button type="button" class="link text-[var(--primary)]" onclick={() => copy(item.url)}>复制地址</button>
                    <button type="button" class="link text-[var(--primary)]" disabled={notice.busy} onclick={() => remove(item)}>删除</button>
                </div>
            </div>
        </li>
    {/each}
</ul>
{#if items.length === 0}<div class="card-base px-6 py-4 text-50">{notice.busy ? "读取中…" : "还没有图片。"}</div>{/if}
{#if cursor}<button type="button" class="button self-start" disabled={notice.busy} onclick={load}>更多</button>{/if}
