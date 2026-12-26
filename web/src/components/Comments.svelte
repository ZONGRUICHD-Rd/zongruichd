<script lang="ts">
import I18nKey from "@i18n/i18nKey";
import { i18n } from "@i18n/translation";
import Icon from "@iconify/svelte";
import { publicApi } from "@utils/api-client";
import { formatDateTime } from "@utils/date-utils";
import { loadTurnstile } from "@utils/turnstile";
import { onMount } from "svelte";
import type { Comment } from "@/types/api";

let { slug, siteKey }: { slug: string; siteKey: string | null } = $props();

const NICKNAME = "zr-comment-nickname";

let comments: Comment[] = $state([]);
let cursor: string | null = $state(null);
let status: "loading" | "ready" | "error" = $state("loading");
let nickname = $state(localStorage.getItem(NICKNAME) ?? "");
let body = $state("");
let replyTo: Comment | null = $state(null);
let token = $state("");
let sending = $state(false);
let notice = $state("");
let failed = $state(false);
let textarea: HTMLTextAreaElement | undefined = $state();

const ready = $derived(!sending && token && nickname.trim() && body.trim());

async function load() {
	try {
		const page = await publicApi.comments(slug, cursor);
		comments.push(...page.items);
		cursor = page.nextCursor;
		status = "ready";
	} catch {
		status = "error";
	}
}
onMount(load);

let widget: string | undefined;
function turnstile(slot: HTMLElement) {
	let gone = false;
	loadTurnstile()
		.then((api) => {
			if (gone) return;
			widget = api.render(slot, {
				sitekey: siteKey ?? "",
				action: "turnstile-spin-v1",
				theme: document.documentElement.classList.contains("dark")
					? "dark"
					: "light",
				size: "flexible",
				callback: (value) => {
					token = value;
				},
				"expired-callback": () => {
					token = "";
				},
				"error-callback": () => {
					token = "";
				},
			});
		})
		.catch(() => {
			failed = true;
			notice = "人机验证加载失败，刷新页面后才能发表评论。";
		});
	return {
		destroy() {
			gone = true;
			if (widget) window.turnstile?.remove(widget);
		},
	};
}

function reply(comment: Comment) {
	replyTo = comment;
	textarea?.focus();
}

async function submit(event: SubmitEvent) {
	event.preventDefault();
	if (!ready) return;
	sending = true;
	notice = "";
	failed = false;
	try {
		const { comment } = await publicApi.postComment(slug, {
			nickname: nickname.trim(),
			body: body.trim(),
			parentId: replyTo?.id,
			turnstileToken: token,
		});
		localStorage.setItem(NICKNAME, nickname.trim());
		const thread = comments.find((item) => item.id === replyTo?.id);
		(thread?.replies ?? comments).push(comment);
		body = "";
		replyTo = null;
		notice = "评论已发表。";
	} catch (error) {
		failed = true;
		notice = (error as Error).message;
	} finally {
		sending = false;
		// A token works only once.
		token = "";
		if (widget) window.turnstile?.reset(widget);
	}
}
</script>

{#snippet entry(comment: Comment, thread: Comment)}
    <div class="flex items-baseline gap-3">
        <span class="font-bold text-75">{comment.status === "deleted" ? "已删除" : comment.nickname}</span>
        <time class="text-sm text-30" datetime={comment.createdAt}>{formatDateTime(comment.createdAt)}</time>
        {#if siteKey && comment.status === "visible"}
            <button type="button" class="ml-auto link text-sm text-[var(--primary)] font-medium" onclick={() => reply(thread)}>回复</button>
        {/if}
    </div>
    <p class="mt-1 text-75 whitespace-pre-wrap break-words">{comment.status === "deleted" ? "这条评论已被删除。" : comment.body}</p>
{/snippet}

<section class="card-base px-6 md:px-9 py-6 mb-4" aria-label={i18n(I18nKey.comments)}>
    <h2 class="title-mark mb-4">
        {i18n(I18nKey.comments)}
    </h2>

    <div aria-live="polite">
        {#if status === "loading"}
            <p class="text-50">读取中…</p>
        {:else if status === "error"}
            <p class="text-50">评论读取失败，刷新页面再试一次。</p>
        {:else if comments.length === 0}
            <p class="text-50">{siteKey ? "还没有评论，来写第一条。" : "还没有评论。"}</p>
        {/if}
        <ol>
            {#each comments as comment (comment.id)}
                <li class="py-4 border-b border-dashed border-[var(--line-divider)]">
                    {@render entry(comment, comment)}
                    {#if comment.replies.length > 0}
                        <ol class="mt-3 pl-5 border-l-2 border-[var(--btn-regular-bg)] flex flex-col gap-3">
                            {#each comment.replies as child (child.id)}
                                <li>{@render entry(child, comment)}</li>
                            {/each}
                        </ol>
                    {/if}
                </li>
            {/each}
        </ol>
        {#if cursor}
            <button type="button" class="button mt-4" onclick={load}>更多评论</button>
        {/if}
    </div>

    {#if siteKey}
        <form class="mt-6 flex flex-col gap-3" onsubmit={submit}>
            {#if replyTo}
                <div class="flex items-center gap-2 text-sm text-50">
                    <Icon icon="material-symbols:reply-rounded" class="text-lg"></Icon>回复 {replyTo.nickname}
                    <button type="button" class="link text-[var(--primary)] font-medium" onclick={() => { replyTo = null; }}>取消</button>
                </div>
            {/if}
            <label class="text-sm text-50">昵称
                <input class="field" bind:value={nickname} maxlength="24" required autocomplete="nickname">
            </label>
            <label class="text-sm text-50">内容
                <textarea class="field" bind:this={textarea} bind:value={body} rows="4" maxlength="2000" required></textarea>
            </label>
            <p class="text-sm text-50">评论会公开显示，只保存昵称和内容，请不要写私人信息。</p>
            <div use:turnstile></div>
            <div class="flex items-center gap-4">
                <button type="submit" disabled={!ready} class="button">
                    {sending ? "发表中…" : "发表评论"}
                </button>
                <p role="status" class="text-sm {failed ? 'text-red-600 dark:text-red-400' : 'text-50'}">{notice}</p>
            </div>
        </form>
    {:else}
        <p class="mt-4 text-sm text-50">评论功能暂时关闭。</p>
    {/if}
</section>
