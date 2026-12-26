<script lang="ts">
import { ApiError, adminApi } from "@utils/api-client";
import { formatDateTime } from "@utils/date-utils";
import { getPostUrlBySlug } from "@utils/url-utils";
import { onDestroy } from "svelte";
import type {
	AdminArticle,
	ArticleInput,
	ArticleRevision,
	RichDocument,
} from "@/types/api";
import { REVISION_REASON, toLocalInput, toSlug } from "../labels";
import { Notice } from "../notice.svelte";
import Dialog from "../parts/Dialog.svelte";
import ImageField from "../parts/ImageField.svelte";
import PageHead from "../parts/PageHead.svelte";
import RichEditor from "../parts/RichEditor.svelte";
import StatusPill from "../parts/StatusPill.svelte";
import { router } from "../router.svelte";

// Every change goes to localStorage at once and, for an article the server
// already has, to the server after three quiet seconds. The server refuses to
// save on top of a revision it does not expect, so two tabs cannot overwrite
// each other.

let { id }: { id: string | null } = $props();

type Fields = Omit<ArticleInput, "revision" | "checkpoint" | "reason">;
type Draft = Fields & { savedAt: string };

const LOCAL_DELAY = 450;
const SERVER_DELAY = 3_000;
const CHECKPOINT_EVERY = 5 * 60_000;

const notice = new Notice();
let ready = $state(false);
let saved: AdminArticle | null = $state.raw(null);
let revisions: ArticleRevision[] = $state([]);
let revisionsOpen = $state(false);
let found: Draft | null = $state.raw(null);
let saveState: "clean" | "changed" | "saving" | "conflict" | "offline" =
	$state("clean");
let scheduledAt = $state("");
let editor: ReturnType<typeof RichEditor> | undefined = $state();

let content: RichDocument = $state.raw({
	type: "doc",
	content: [{ type: "paragraph" }],
});
let form = $state({
	title: "",
	slug: "",
	isPinned: false,
	summary: "",
	coverUrl: "",
	tags: "",
	writingMode: "horizontal" as ArticleInput["writingMode"],
	contentLanguage: "zh-CN" as ArticleInput["contentLanguage"],
});

// Counts changes. The article is saved when both numbers agree.
let changes = 0;
let savedChanges = 0;
let lastCheckpoint = Date.now();
let localTimer: ReturnType<typeof setTimeout>;
let serverTimer: ReturnType<typeof setTimeout>;

const draftKey = () => `zr-article-draft:${saved?.id ?? "new"}`;

function readDraft(): Draft | null {
	try {
		return JSON.parse(localStorage.getItem(draftKey()) ?? "null");
	} catch {
		return null;
	}
}

function fields(): Fields {
	const tags = form.tags.split(/[,，]/).map((tag) => tag.trim());
	return {
		...$state.snapshot(form),
		title: form.title.trim(),
		slug: form.slug.trim(),
		summary: form.summary.trim(),
		coverUrl: form.coverUrl || null,
		tags: tags.filter(Boolean),
		contentJson: content,
	};
}

function fill(from: Fields) {
	form = {
		title: from.title,
		slug: from.slug,
		isPinned: from.isPinned,
		summary: from.summary,
		coverUrl: from.coverUrl ?? "",
		tags: from.tags.join("，"),
		writingMode: from.writingMode,
		contentLanguage: from.contentLanguage,
	};
	content = from.contentJson;
	editor?.setContent(content);
}

/** Takes over what the server has, as the state without changes. */
function accept(article: AdminArticle) {
	saved = article;
	scheduledAt = toLocalInput(article.scheduledAt);
	fill(article);
	savedChanges = ++changes;
	settled();
}

function settled() {
	clearTimeout(localTimer);
	clearTimeout(serverTimer);
	router.unsaved = false;
	saveState = "clean";
	localStorage.removeItem(draftKey());
}

function changed() {
	changes++;
	router.unsaved = true;
	if (saveState !== "conflict") saveState = "changed";
	clearTimeout(localTimer);
	localTimer = setTimeout(() => {
		const draft: Draft = { ...fields(), savedAt: new Date().toISOString() };
		try {
			localStorage.setItem(draftKey(), JSON.stringify(draft));
		} catch {
			notice.fail("浏览器存不了本机草稿，请手动保存。");
		}
	}, LOCAL_DELAY);
	planAutosave();
}

function planAutosave() {
	clearTimeout(serverTimer);
	if (!saved || saveState === "conflict") return;
	serverTimer = setTimeout(() => save("autosave"), SERVER_DELAY);
}

let queue: Promise<unknown> = Promise.resolve();

/** Saves one after another. Says whether everything is on the server. */
function save(reason: "manual" | "autosave"): Promise<boolean> {
	const result = queue.then(() => saveNow(reason));
	queue = result;
	return result;
}

async function saveNow(reason: "manual" | "autosave"): Promise<boolean> {
	if (saved && changes === savedChanges) return true;
	const body: ArticleInput = { ...fields(), reason };
	if (!body.title || !body.slug) {
		if (reason === "manual") notice.fail("标题和链接名都要填。");
		return false;
	}
	const at = changes;
	const isNew = !saved;
	const newDraftKey = draftKey();
	body.checkpoint =
		reason === "autosave" && Date.now() - lastCheckpoint > CHECKPOINT_EVERY;
	saveState = "saving";
	try {
		const { article } = saved
			? await adminApi.updateArticle(saved.id, {
					...body,
					revision: saved.revision,
				})
			: await adminApi.createArticle(body);
		saved = article;
		savedChanges = at;
		if (body.checkpoint) lastCheckpoint = Date.now();
		if (isNew) {
			localStorage.removeItem(newDraftKey);
			router.rename(`/console/articles/${article.id}/`);
		}
		if (changes === at) settled();
		else {
			saveState = "changed";
			planAutosave();
		}
		if (reason === "manual") {
			notice.say("已保存。");
			revisions = (await adminApi.revisions(article.id)).items;
		}
		return changes === at;
	} catch (error) {
		const { status, message } = error as ApiError;
		if (status === 409 && message.includes("改过")) {
			saveState = "conflict";
			notice.fail(
				"服务器上有更新的版本，可能在别的标签页改过。这里的内容已存为本机草稿，刷新页面后可以选择恢复。",
			);
		} else {
			saveState = status === 0 ? "offline" : "changed";
			notice.fail(
				status === 0 ? "连不上服务器，内容已存在这台设备上。" : message,
			);
		}
		return false;
	}
}

notice.run(async () => {
	if (id) {
		const [{ article }, history] = await Promise.all([
			adminApi.article(id),
			adminApi.revisions(id),
		]);
		saved = article;
		const draft = readDraft();
		if (draft && draft.savedAt > article.updatedAt) found = draft;
		revisions = history.items;
		scheduledAt = toLocalInput(article.scheduledAt);
		fill(article);
	} else {
		found = readDraft();
	}
	ready = true;
});

const online = () => {
	if (changes !== savedChanges && saved) save("autosave");
};
addEventListener("online", online);
onDestroy(() => {
	removeEventListener("online", online);
	clearTimeout(localTimer);
	clearTimeout(serverTimer);
});

function restoreDraft() {
	if (!found) return;
	fill(found);
	found = null;
	changed();
}

function dropDraft() {
	localStorage.removeItem(draftKey());
	found = null;
}

/** Saves first, so that the action applies to what is on the screen. */
function act(
	done: string,
	action: (article: AdminArticle) => Promise<{ article: AdminArticle }>,
) {
	return notice.run(async () => {
		if (!(await save("manual")) || !saved) return notice.text;
		accept((await action(saved)).article);
		revisions = (await adminApi.revisions(saved.id)).items;
		return done;
	});
}

const move = (action: "publish" | "unpublish" | "archive", done: string) =>
	act(done, (article) =>
		adminApi.moveArticle(article.id, action, article.revision),
	);

const schedule = () =>
	act("已设定发布时间。", (article) =>
		adminApi.scheduleArticle(
			article.id,
			article.revision,
			new Date(scheduledAt).toISOString(),
		),
	);

async function restore(stored: number) {
	if (!confirm(`恢复到第 ${stored} 版？现在的内容会留在修订历史里。`)) return;
	revisionsOpen = false;
	await act(`已恢复到第 ${stored} 版。`, (article) =>
		adminApi.restoreRevision(article.id, stored, article.revision),
	);
}

function translate() {
	const question =
		"用 DeepSeek 把标题、摘要和正文转成繁体？编辑区的内容会被替换。";
	if (!confirm(question)) return;
	notice.run(async () => {
		const at = changes;
		const { title, summary, contentJson } = fields();
		const result = await adminApi.translate({ title, summary, contentJson });
		if (changes !== at) {
			throw new Error("转换期间内容又改过，没有替换。请重新转换。");
		}
		fill({ ...fields(), ...result, contentLanguage: "zh-Hant" });
		changed();
		return "已转成繁体，检查一下再发布。";
	});
}

const stateText = $derived(
	{
		clean: saved ? "已保存" : "",
		changed: saved ? "有修改" : "只存在这台设备上",
		saving: "保存中…",
		conflict: "版本冲突",
		offline: "离线",
	}[saveState],
);
</script>

<PageHead title={id ? "编辑文章" : "写文章"} {notice}>
    <span class="text-sm text-50" role="status">{stateText}</span>
    {#if revisions.length > 0}<button type="button" class="button" onclick={() => { revisionsOpen = true; }}>修订历史</button>{/if}
    <button type="button" class="button-solid" disabled={!ready || saveState === "saving"} onclick={() => save("manual")}>保存</button>
</PageHead>

{#if found}
    <div class="card-base px-6 py-3 flex flex-wrap items-center gap-3 text-75">
        这台设备上有 {formatDateTime(found.savedAt)} 的草稿，比服务器上的新。
        <button type="button" class="button" onclick={restoreDraft}>恢复</button>
        <button type="button" class="link text-50" onclick={dropDraft}>丢弃</button>
    </div>
{/if}

{#if ready}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="grid xl:grid-cols-[minmax(0,1fr)_17rem] gap-4 items-start">
        <section class="card-base !overflow-visible px-6 md:px-9 py-6" oninput={(event) => { if (event.target instanceof HTMLTextAreaElement) changed(); }}>
            <textarea class="w-full bg-transparent outline-0 resize-none [field-sizing:content] font-bold text-3xl text-90" rows="1" maxlength="200" placeholder="标题" aria-label="标题" bind:value={form.title}></textarea>
            <textarea class="w-full mt-2 bg-transparent outline-0 resize-none [field-sizing:content] text-75" rows="1" maxlength="500" placeholder="摘要，显示在列表、搜索结果和分享卡片里" aria-label="摘要" bind:value={form.summary}></textarea>
            <RichEditor bind:this={editor} {content} vertical={form.writingMode === "vertical-rl"} onchange={(next) => { content = next; changed(); }} />
        </section>

        <aside class="flex flex-col gap-4">
            <section class="card-base p-5 flex flex-col gap-3">
                <h2 class="title-mark">发布</h2>
                {#if saved}<p class="flex items-center gap-2 text-sm text-50"><StatusPill status={saved.status} />第 {saved.revision} 版</p>{/if}
                {#if saved?.status === "published"}
                    <a href={getPostUrlBySlug(saved.slug)} target="_blank" class="button">打开文章</a>
                    <button type="button" class="button" disabled={notice.busy} onclick={() => move("unpublish", "已撤回为草稿。")}>撤回为草稿</button>
                {:else}
                    <button type="button" class="button-solid" disabled={notice.busy} onclick={() => move("publish", "已发布。")}>立即发布</button>
                    <label class="text-sm text-50">定时发布
                        <input class="field" type="datetime-local" bind:value={scheduledAt}>
                    </label>
                    <button type="button" class="button" disabled={notice.busy || !scheduledAt} onclick={schedule}>设定发布时间</button>
                {/if}
                {#if saved && saved.status !== "archived"}
                    <button type="button" class="button" disabled={notice.busy} onclick={() => move("archive", "已归档。")}>归档</button>
                {/if}
            </section>

            <section class="card-base p-5 flex flex-col gap-3" oninput={changed}>
                <h2 class="title-mark">设置</h2>
                <label class="text-sm text-50">链接名
                    <input class="field" value={form.slug} maxlength="160" placeholder="my-article" oninput={(event) => { form.slug = event.currentTarget.value = toSlug(event.currentTarget.value); }}>
                    只用小写字母、数字和连字符
                </label>
                <label class="text-sm text-50">标签，用逗号分开
                    <input class="field" bind:value={form.tags}>
                </label>
                <label class="text-sm text-50">排版
                    <select class="field" bind:value={form.writingMode}>
                        <option value="horizontal">横排</option><option value="vertical-rl">直排，从右往左</option>
                    </select>
                </label>
                <label class="text-sm text-50">语言
                    <select class="field" bind:value={form.contentLanguage}>
                        <option value="zh-CN">简体中文</option><option value="zh-Hant">繁体中文</option>
                    </select>
                </label>
                <label class="flex items-center gap-2 text-75"><input type="checkbox" bind:checked={form.isPinned}> 置顶</label>
                <ImageField label="封面" bind:value={form.coverUrl} onchange={changed} />
            </section>

            <section class="card-base p-5 flex flex-col gap-3">
                <h2 class="title-mark">转成繁体</h2>
                <p class="text-sm text-50">由服务器调用 DeepSeek 转换标题、摘要、正文和图注。</p>
                <button type="button" class="button" disabled={notice.busy || !form.title.trim()} onclick={translate}>转成繁体</button>
            </section>
        </aside>
    </div>
{/if}

<Dialog title="修订历史" bind:open={revisionsOpen}>
    <ol>
        {#each revisions as revision (revision.id)}
            <li class="flex items-center gap-3 py-2 border-b border-dashed border-[var(--line-divider)] last:border-b-0">
                <span class="font-bold">第 {revision.revision} 版</span>
                <span class="text-sm text-50">{formatDateTime(revision.createdAt)}，{REVISION_REASON[revision.reason] ?? revision.reason}</span>
                <button type="button" class="button ml-auto" disabled={notice.busy} onclick={() => restore(revision.revision)}>恢复</button>
            </li>
        {/each}
    </ol>
</Dialog>
