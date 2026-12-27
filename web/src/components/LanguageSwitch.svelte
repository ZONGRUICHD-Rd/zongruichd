<script lang="ts">
import Icon from "@iconify/svelte";
import { LANGUAGE_COOKIE, LANGUAGES } from "@/i18n";
import { language, text } from "@/i18n/client";

const chosen = () =>
	document.cookie
		.split("; ")
		.find((cookie) => cookie.startsWith(`${LANGUAGE_COOKIE}=`))
		?.slice(LANGUAGE_COOKIE.length + 1) ?? "";

const current = chosen();
const choices = [["", text.followDevice], ...Object.entries(LANGUAGES)];

let box: HTMLElement;
let button: HTMLButtonElement;
let open = $state(false);

function choose(value: string) {
	const year = 60 * 60 * 24 * 365;
	// biome-ignore lint/suspicious/noDocumentCookie: the Cookie Store API is not in every browser
	document.cookie = `${LANGUAGE_COOKIE}=${value}; Path=/; Max-Age=${value ? year : 0}; SameSite=Lax`;
	location.reload();
}

function onkeydown(event: KeyboardEvent) {
	if (!open || event.key !== "Escape") return;
	open = false;
	button.focus();
}
</script>

<!-- The "back" button may bring up a page from before the choice. -->
<svelte:window
    onclick={(event) => { if (!box.contains(event.target as Node)) open = false; }}
    onpageshow={(event) => { if (event.persisted && chosen() !== current) location.reload(); }}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="language" bind:this={box} {onkeydown}>
    <button type="button" class="icon-button" bind:this={button} aria-label={text.language} title={text.language} aria-expanded={open} onclick={() => { open = !open; }}>
        <Icon icon="material-symbols:language"></Icon>
    </button>
    {#if open}
        <ul aria-label={text.language}>
            {#each choices as [value, name] (value)}
                <li>
                    <button type="button" lang={value || language} aria-pressed={value === current} onclick={() => choose(value)}>
                        {name}
                        {#if value === current}<Icon icon="material-symbols:check-rounded"></Icon>{/if}
                    </button>
                </li>
            {/each}
        </ul>
    {/if}
</div>

<style>
  .language {
    position: relative;
  }
  ul {
    position: absolute;
    right: 0;
    top: calc(100% + 0.25rem);
    min-width: 10.5rem;
    padding: 0.375rem;
    border: 1px solid var(--line);
    border-radius: 0.75rem;
    background: var(--bg-raised);
  }
  li button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    padding: 0.5rem 0.75rem;
    border-radius: 0.5rem;
    white-space: nowrap;
    text-align: left;
  }
  li button:hover {
    background: var(--bg-sunk);
  }
</style>
