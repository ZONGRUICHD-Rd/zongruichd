<script lang="ts">
import Icon from "@iconify/svelte";
import { publicApi } from "@utils/api-client";
import { formatDate } from "@utils/date-utils";
import { getPostUrlBySlug } from "@utils/url-utils";
import { text } from "@/i18n/client";
import type { ArticleSummary } from "@/types/api";

let dialog: HTMLDialogElement;
let keyword = $state("");
let result: ArticleSummary[] = $state([]);
let message = $state("");
let latest = 0;

async function search(input: string) {
	const attempt = ++latest;
	if (!input) {
		result = [];
		message = "";
		return;
	}
	// Wait for a pause in the typing.
	await new Promise((resolve) => setTimeout(resolve, 250));
	if (attempt !== latest) return;

	let found: ArticleSummary[] = [];
	let problem = "";
	try {
		found = (await publicApi.search(input)).items;
	} catch {
		problem = text.searchFailed;
	}
	if (attempt !== latest) return;
	result = found;
	message = problem || (found.length ? "" : text.nothingFound);
}

$effect(() => {
	search(keyword.trim());
});
</script>

<button type="button" class="icon-button" aria-label={text.search} title={text.search} onclick={() => dialog.showModal()}>
    <Icon icon="material-symbols:search-rounded"></Icon>
</button>

<!-- A click on the backdrop reaches the dialog itself, not its content. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} class="search" aria-label={text.search} onclick={(event) => { if (event.target === dialog) dialog.close(); }}>
    <div class="p-4">
        <div class="flex items-center gap-2">
            <!-- svelte-ignore a11y_autofocus -->
            <input class="field !mt-0" type="search" placeholder={text.search} aria-label={text.search} bind:value={keyword} autofocus>
            <button type="button" class="icon-button" aria-label={text.close} onclick={() => dialog.close()}>
                <Icon icon="material-symbols:close-rounded"></Icon>
            </button>
        </div>
        <p role="status" class="text-50" class:mt-3={message}>{message}</p>
        {#if result.length > 0}
            <ul class="mt-3">
                {#each result as item (item.slug)}
                    <li>
                        <a href={getPostUrlBySlug(item.slug)} class="block px-3 py-2.5 rounded-lg hover:bg-[var(--bg-sunk)]">
                            <span class="block font-medium">{item.title}</span>
                            <span class="block text-sm text-50 line-clamp-2">{item.summary || formatDate(item.publishedAt)}</span>
                        </a>
                    </li>
                {/each}
            </ul>
        {/if}
    </div>
</dialog>

<style>
  .search {
    width: min(38rem, calc(100% - 2rem));
    max-height: 75vh;
    margin: 12vh auto auto;
    padding: 0;
    overflow-y: auto;
    border: 1px solid var(--line);
    border-radius: 1rem;
    background: var(--bg-raised);
    color: var(--ink);
  }
  .search::backdrop {
    background: rgb(20 20 19 / 0.45);
  }
</style>
