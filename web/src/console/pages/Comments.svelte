<script lang="ts">
import { adminApi } from "@utils/api-client";
import { formatDateTime } from "@utils/date-utils";
import { getPostUrlBySlug } from "@utils/url-utils";
import type { AdminComment } from "@/types/api";
import { Notice } from "../notice.svelte";
import Filters from "../parts/Filters.svelte";
import PageHead from "../parts/PageHead.svelte";
import StatusPill from "../parts/StatusPill.svelte";

const notice = new Notice();
let status = $state("");
let items: AdminComment[] = $state([]);
let cursor: string | null = $state(null);

function load(wanted: string, more = false) {
	status = wanted;
	return notice.run(async () => {
		const page = await adminApi.comments(wanted, more ? cursor : null);
		if (wanted !== status) return;
		items = more ? [...items, ...page.items] : page.items;
		cursor = page.nextCursor;
	});
}
load("");

function moderate(index: number, action: "hide" | "restore" | "delete") {
	const question = "删除这条评论？原处会显示「已删除」，它的回复保留。";
	if (action === "delete" && !confirm(question)) return;
	notice.run(async () => {
		const { comment } = await adminApi.moderateComment(items[index].id, action);
		items[index] = comment;
	});
}
</script>

<PageHead title="评论" {notice} />
<Filters options={["visible", "hidden", "deleted"]} value={status} onpick={load} />
<ul class="card-base px-6 py-2">
    {#each items as comment, index (comment.id)}
        <li class="py-4 border-b border-dashed border-[var(--line-divider)] last:border-b-0">
            <div class="flex flex-wrap items-center gap-3">
                <span class="font-bold text-90">{comment.nickname}</span>
                <span class="text-sm text-50">{formatDateTime(comment.createdAt)}，<a href={getPostUrlBySlug(comment.article.slug)} target="_blank" class="link text-[var(--primary)]">{comment.article.title}</a></span>
                <span class="ml-auto"><StatusPill status={comment.status} /></span>
            </div>
            <p class="my-2 text-75 whitespace-pre-wrap break-words">{comment.body}</p>
            {#if comment.status !== "deleted"}
                <div class="flex gap-3 text-sm">
                    {#if comment.status === "visible"}
                        <button type="button" class="link text-[var(--primary)]" disabled={notice.busy} onclick={() => moderate(index, "hide")}>隐藏</button>
                    {:else}
                        <button type="button" class="link text-[var(--primary)]" disabled={notice.busy} onclick={() => moderate(index, "restore")}>恢复显示</button>
                    {/if}
                    <button type="button" class="link text-[var(--primary)]" disabled={notice.busy} onclick={() => moderate(index, "delete")}>删除</button>
                </div>
            {/if}
        </li>
    {:else}
        <li class="py-2 text-50">{notice.busy ? "读取中…" : "没有评论。"}</li>
    {/each}
    {#if cursor}<li><button type="button" class="button my-3" disabled={notice.busy} onclick={() => load(status, true)}>更多</button></li>{/if}
</ul>
