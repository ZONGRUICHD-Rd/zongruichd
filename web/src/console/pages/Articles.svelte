<script lang="ts">
import { adminApi } from "@utils/api-client";
import { formatDateTime } from "@utils/date-utils";
import type { AdminArticleSummary } from "@/types/api";
import { Notice } from "../notice.svelte";
import Filters from "../parts/Filters.svelte";
import PageHead from "../parts/PageHead.svelte";
import StatusPill from "../parts/StatusPill.svelte";

const notice = new Notice();
let status = $state("");
let items: AdminArticleSummary[] = $state([]);
let cursor: string | null = $state(null);

function load(wanted: string, more = false) {
	status = wanted;
	return notice.run(async () => {
		const page = await adminApi.articles(wanted, more ? cursor : null);
		if (wanted !== status) return;
		items = more ? [...items, ...page.items] : page.items;
		cursor = page.nextCursor;
	});
}
load("");
</script>

<PageHead title="文章" {notice}>
    <a href="/console/articles/new/" class="button-solid">写文章</a>
</PageHead>
<Filters options={["published", "draft", "scheduled", "archived"]} value={status} onpick={load} />
<div class="card-base p-3">
    {#each items as article (article.id)}
        <a href="/console/articles/{article.id}/" class="btn-plain !justify-start gap-3 min-h-14 px-3 py-2 rounded-lg">
            <span class="min-w-0">
                <span class="block font-bold truncate">{article.title}</span>
                <span class="block text-sm text-50 truncate">{[article.isPinned && "置顶", ...article.tags].filter(Boolean).join(" / ")}</span>
            </span>
            <span class="ml-auto shrink-0 text-sm text-50"><span class="hidden sm:inline">
                {article.status === "scheduled" && article.scheduledAt ? `${formatDateTime(article.scheduledAt)} 发布` : formatDateTime(article.updatedAt)}
            </span></span>
            <StatusPill status={article.status} />
        </a>
    {:else}
        <p class="px-3 py-2 text-50">{notice.busy ? "正在加载…" : "暂无文章。"}</p>
    {/each}
    {#if cursor}<button type="button" class="button m-3" disabled={notice.busy} onclick={() => load(status, true)}>更多</button>{/if}
</div>
