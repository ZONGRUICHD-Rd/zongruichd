<script lang="ts">
import MediaPicker from "./MediaPicker.svelte";

let {
	label,
	value = $bindable(),
	onchange,
}: { label: string; value: string; onchange: () => void } = $props();
let picking = $state(false);

function set(url: string) {
	value = url;
	onchange();
}
</script>

<div class="text-sm text-50">{label}
    <div class="flex items-center gap-2 mt-1">
        {#if value}<img src={value} alt="" class="h-16 w-24 rounded-lg object-cover">{/if}
        <button type="button" class="button" onclick={() => { picking = true; }}>{value ? "换一张" : "选择图片"}</button>
        {#if value}<button type="button" class="link" onclick={() => set("")}>移除</button>{/if}
    </div>
</div>
<MediaPicker bind:open={picking} onpick={set} />
