<script lang="ts">
import type { Snippet } from "svelte";
import type { Notice } from "../notice.svelte";

let {
	title,
	notice,
	children,
}: { title: string; notice: Notice; children?: Snippet } = $props();

$effect(() => {
	document.title = `${title} - 后台`;
});
</script>

<header class="card-base px-6 py-4 flex flex-wrap items-center gap-2 min-h-[4.5rem]">
    <h1 class="title-mark !text-xl mr-auto">{title}</h1>
    {@render children?.()}
</header>
{#if notice.text}
    <div class="card-base px-6 py-3 flex items-center gap-4 {notice.ok ? 'text-75' : 'text-red-600 dark:text-red-400'}" role={notice.ok ? "status" : "alert"}>
        <span class="mr-auto">{notice.text}</span>
        <button type="button" class="link text-sm text-50" onclick={() => notice.say("")}>关闭</button>
    </div>
{/if}
