<script lang="ts">
let { codes }: { codes: string[] } = $props();
let copied = $state(false);

async function copy() {
	await navigator.clipboard.writeText(codes.join("\n"));
	copied = true;
}
</script>

<ol class="grid grid-cols-2 gap-2 my-4 font-mono text-90">
    {#each codes as code (code)}<li class="rounded-lg bg-[var(--btn-regular-bg)] px-3 py-2 text-center">{code}</li>{/each}
</ol>
<button type="button" class="button" onclick={copy}>{copied ? "已复制" : "复制全部"}</button>
