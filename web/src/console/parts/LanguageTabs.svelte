<script lang="ts">
import { LANGUAGES, type Language } from "../translations";

let { language = $bindable() }: { language: Language } = $props();
const all = Object.entries(LANGUAGES) as [Language, string][];
</script>

<div class="card-base px-6 py-3 flex flex-wrap items-center gap-2">
    {#each all as [value, name] (value)}
        <button type="button" class={value === language ? "button-solid" : "button"} aria-pressed={value === language} onclick={() => { language = value; }}>{name}</button>
    {/each}
    {#if language !== "zh-CN"}<p class="text-sm text-50 ml-2">留空的栏位会显示简体原文。</p>{/if}
</div>
