<script lang="ts">
import Icon from "@iconify/svelte";
import { publicApi } from "@utils/api-client";
import { formatDateTime } from "@utils/date-utils";
import { loadTurnstile } from "@utils/turnstile";
import { onMount } from "svelte";
import { language, text } from "@/i18n/client";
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
				language: language === "zh-Hant" ? "zh-TW" : language,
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
			notice = text.challengeFailed;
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
		notice = text.posted;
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
        <span class="font-bold text-75">{comment.status === "deleted" ? text.deleted : comment.nickname}</span>
        <time class="text-sm text-50" datetime={comment.createdAt}>{formatDateTime(comment.createdAt)}</time>
        {#if siteKey && comment.status === "visible"}
            <button type="button" class="ml-auto link text-sm" onclick={() => reply(thread)}>{text.reply}</button>
        {/if}
    </div>
    <p class="mt-1 text-75 whitespace-pre-wrap break-words">{comment.status === "deleted" ? text.commentDeleted : comment.body}</p>
{/snippet}

<section aria-labelledby="comments-title">
    <h2 class="title-mark !text-2xl mb-4" id="comments-title">{text.comments}</h2>

    <div aria-live="polite">
        {#if status === "loading"}
            <p class="text-50">{text.loading}</p>
        {:else if status === "error"}
            <p class="text-50">{text.commentsFailed}</p>
        {:else if comments.length === 0}
            <p class="text-50">{text.noComments}</p>
        {/if}
        <ol>
            {#each comments as comment (comment.id)}
                <li class="py-4 border-b border-[var(--line)]">
                    {@render entry(comment, comment)}
                    {#if comment.replies.length > 0}
                        <ol class="mt-3 pl-5 border-l-2 border-[var(--line)] flex flex-col gap-3">
                            {#each comment.replies as child (child.id)}
                                <li>{@render entry(child, comment)}</li>
                            {/each}
                        </ol>
                    {/if}
                </li>
            {/each}
        </ol>
        {#if cursor}
            <button type="button" class="button mt-4" onclick={load}>{text.moreComments}</button>
        {/if}
    </div>

    {#if siteKey}
        <form class="mt-6 flex flex-col gap-3" onsubmit={submit}>
            {#if replyTo}
                <div class="flex items-center gap-2 text-sm text-50">
                    <Icon icon="material-symbols:reply-rounded" class="text-lg"></Icon>{text.replyTo(replyTo.nickname)}
                    <button type="button" class="link" onclick={() => { replyTo = null; }}>{text.cancel}</button>
                </div>
            {/if}
            <label class="text-sm text-50">{text.nickname}
                <input class="field" bind:value={nickname} maxlength="24" required autocomplete="nickname">
            </label>
            <label class="text-sm text-50">{text.comment}
                <textarea class="field" bind:this={textarea} bind:value={body} rows="4" maxlength="2000" required></textarea>
            </label>
            <p class="text-sm text-50">{text.commentNotice}</p>
            <div use:turnstile></div>
            <div class="flex items-center gap-4">
                <button type="submit" disabled={!ready} class="button-solid">
                    {sending ? text.posting : text.post}
                </button>
                <p role="status" class="text-sm {failed ? 'text-[var(--danger)]' : 'text-50'}">{notice}</p>
            </div>
        </form>
    {:else}
        <p class="mt-4 text-sm text-50">{text.commentsClosed}</p>
    {/if}
</section>
