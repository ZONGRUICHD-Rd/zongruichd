<script lang="ts">
import Icon from "@iconify/svelte";
import { adminApi } from "@utils/api-client";
import type { AdminGalleryImage, GalleryStatus } from "@/types/api";
import { IMAGE_TYPES } from "../labels";
import { Notice } from "../notice.svelte";
import Dialog from "../parts/Dialog.svelte";
import Filters from "../parts/Filters.svelte";
import PageHead from "../parts/PageHead.svelte";
import StatusPill from "../parts/StatusPill.svelte";

const notice = new Notice();
const formNotice = new Notice();
let status = $state("");
let items: AdminGalleryImage[] = $state.raw([]);

let open = $state(false);
let editing: AdminGalleryImage | null = $state.raw(null);
let input = $state({ title: "", caption: "", alt: "" });
let files: FileList | undefined = $state();
let keepSize = $state(true);

/** All of them: putting them in order needs the complete list. */
function load(wanted: string) {
	status = wanted;
	return notice.run(async () => {
		const all: AdminGalleryImage[] = [];
		let cursor: string | null = null;
		do {
			const page: Awaited<ReturnType<typeof adminApi.gallery>> =
				await adminApi.gallery(wanted as GalleryStatus | "", cursor);
			all.push(...page.items);
			cursor = page.nextCursor;
		} while (cursor);
		if (wanted === status) items = all;
	});
}
load("");

function edit(image: AdminGalleryImage | null) {
	editing = image;
	const { title = "", caption = "", alt = "" } = image ?? {};
	input = { title, caption, alt };
	files = undefined;
	formNotice.say("");
	open = true;
}

function save(event: SubmitEvent) {
	event.preventDefault();
	formNotice.run(async () => {
		const body = $state.snapshot(input);
		const file = files?.[0];
		if (editing) await adminApi.updateGalleryImage(editing.id, body);
		else if (file) await adminApi.uploadToGallery(file, body, keepSize);
		open = false;
		await load(status);
		notice.say(editing ? "已保存。" : "已上传为草稿，发布后才会公开。");
	});
}

async function act(task: () => Promise<unknown>, done: string) {
	await notice.run(async () => {
		await task();
	});
	if (!notice.ok) return;
	await load(status);
	notice.say(done);
}

function remove(image: AdminGalleryImage) {
	if (!confirm("从图库删除这张图片？原图还会留在媒体库里。")) return;
	act(() => adminApi.deleteGalleryImage(image.id), "已删除。");
}

function move(index: number, by: number) {
	const ids = items.map((item) => item.id);
	[ids[index], ids[index + by]] = [ids[index + by], ids[index]];
	notice.run(async () => {
		items = (await adminApi.reorderGallery(ids)).items;
	});
}
</script>

<PageHead title="图库" {notice}>
    <button type="button" class="button-solid" onclick={() => edit(null)}>上传图片</button>
</PageHead>
<Filters options={["published", "draft", "archived"]} value={status} onpick={load} />
<ul class="grid sm:grid-cols-2 xl:grid-cols-3 gap-4">
    {#each items as image, index (image.id)}
        <li class="card-base">
            <img src={image.url} alt={image.alt} loading="lazy" class="w-full aspect-video object-cover">
            <div class="p-4 flex flex-col gap-2">
                <div class="flex items-center gap-2"><span class="font-bold text-90 truncate mr-auto">{image.title || "无标题"}</span><StatusPill status={image.status} /></div>
                <div class="flex flex-wrap items-center gap-3 text-sm">
                    <button type="button" class="link text-[var(--primary)]" onclick={() => edit(image)}>编辑</button>
                    {#if image.status === "published"}
                        <button type="button" class="link text-[var(--primary)]" onclick={() => act(() => adminApi.moveGalleryImage(image.id, "archive"), "已归档。")}>归档</button>
                    {:else}
                        <button type="button" class="link text-[var(--primary)]" onclick={() => act(() => adminApi.moveGalleryImage(image.id, "publish"), "已发布。")}>发布</button>
                    {/if}
                    <button type="button" class="link text-[var(--primary)]" onclick={() => remove(image)}>删除</button>
                    {#if !status}
                        <span class="ml-auto flex">
                            <button type="button" aria-label="前移" disabled={index === 0 || notice.busy} class="btn-plain h-8 w-8 rounded-lg disabled:opacity-30" onclick={() => move(index, -1)}><Icon icon="material-symbols:chevron-left-rounded" class="text-xl"></Icon></button>
                            <button type="button" aria-label="后移" disabled={index === items.length - 1 || notice.busy} class="btn-plain h-8 w-8 rounded-lg disabled:opacity-30" onclick={() => move(index, 1)}><Icon icon="material-symbols:chevron-right-rounded" class="text-xl"></Icon></button>
                        </span>
                    {/if}
                </div>
            </div>
        </li>
    {/each}
</ul>
{#if items.length === 0}<div class="card-base px-6 py-4 text-50">{notice.busy ? "读取中…" : "没有图片。"}</div>{/if}

<Dialog title={editing ? "编辑图片" : "上传图片"} bind:open>
    <form class="flex flex-col gap-4" onsubmit={save}>
        {#if editing}
            <img src={editing.url} alt="" class="max-h-60 rounded-xl object-contain">
        {:else}
            <label class="text-sm text-50">图片文件<input class="field" type="file" accept={IMAGE_TYPES} bind:files required></label>
            <label class="flex items-center gap-2"><input type="checkbox" bind:checked={keepSize}> 保留原始尺寸</label>
        {/if}
        <label class="text-sm text-50">标题<input class="field" bind:value={input.title} maxlength="200"></label>
        <label class="text-sm text-50">说明<textarea class="field" bind:value={input.caption} maxlength="2000" rows="3"></textarea></label>
        <label class="text-sm text-50">图片里有什么（读屏软件会读出来）<input class="field" bind:value={input.alt} maxlength="300" required></label>
        <span role="alert" class="text-red-600 dark:text-red-400">{formNotice.text}</span>
        <button type="submit" class="button-solid self-end" disabled={formNotice.busy}>{formNotice.busy ? "保存中…" : "保存"}</button>
    </form>
</Dialog>
