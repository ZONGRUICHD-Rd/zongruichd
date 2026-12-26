<script lang="ts">
import { adminApi, publicApi } from "@utils/api-client";
import { formatDateTime } from "@utils/date-utils";
import type { AdminArticleSummary } from "@/types/api";
import { Notice } from "../notice.svelte";
import PageHead from "../parts/PageHead.svelte";
import StatusPill from "../parts/StatusPill.svelte";

let { recoveryCodesLeft }: { recoveryCodesLeft: number } = $props();

const notice = new Notice();
let recent: AdminArticleSummary[] = $state([]);
let numbers: { name: string; value: string }[] = $state([]);

/** The first page is enough here, so a long list only says "50+". */
const countOf = (page: { items: unknown[]; nextCursor: string | null }) =>
	`${page.items.length}${page.nextCursor ? "+" : ""}`;

notice.run(async () => {
	const [all, published, drafts, projects, comments, visitors] =
		await Promise.all([
			adminApi.articles("", null),
			adminApi.articles("published", null),
			adminApi.articles("draft", null),
			adminApi.projects(),
			adminApi.comments("visible", null),
			publicApi.siteStats(),
		]);
	recent = all.items
		.toSorted((a, b) => b.updatedAt.localeCompare(a.updatedAt))
		.slice(0, 6);
	numbers = [
		{ name: "已发布文章", value: countOf(published) },
		{ name: "草稿", value: countOf(drafts) },
		{ name: "作品", value: String(projects.items.length) },
		{ name: "评论", value: countOf(comments) },
		{ name: "访客", value: String(visitors.uniqueVisitors) },
	];
});
</script>

<PageHead title="概览" {notice}>
    <a href="/console/projects/new/" class="button">新建作品</a>
    <a href="/console/articles/new/" class="button-solid">写文章</a>
</PageHead>
{#if recoveryCodesLeft <= 2}
    <div class="card-base px-6 py-4 text-75">恢复码只剩 {recoveryCodesLeft} 条，<a href="/console/security/" class="link text-[var(--primary)] font-medium">去重新生成</a></div>
{/if}
<dl class="grid grid-cols-2 md:grid-cols-5 gap-4">
    {#each numbers as number (number.name)}
        <div class="card-base px-5 py-4 flex flex-col-reverse">
            <dt class="text-sm text-50">{number.name}</dt>
            <dd class="text-2xl font-bold text-90">{number.value}</dd>
        </div>
    {/each}
</dl>
<section class="card-base px-6 py-5">
    <h2 class="title-mark mb-3">最近改过的文章</h2>
    {#each recent as article (article.id)}
        <a href="/console/articles/{article.id}/" class="btn-plain !justify-start gap-3 min-h-11 px-3 -mx-3 rounded-lg">
            <span class="font-medium truncate">{article.title}</span>
            <StatusPill status={article.status} />
            <span class="ml-auto shrink-0 text-sm text-50">{formatDateTime(article.updatedAt)}</span>
        </a>
    {:else}
        {#if !notice.busy}<p class="text-50">还没有文章。</p>{/if}
    {/each}
</section>
