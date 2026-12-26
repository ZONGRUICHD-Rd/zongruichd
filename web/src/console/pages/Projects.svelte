<script lang="ts">
import Icon from "@iconify/svelte";
import { adminApi } from "@utils/api-client";
import type { AdminProject } from "@/types/api";
import { Notice } from "../notice.svelte";
import PageHead from "../parts/PageHead.svelte";
import StatusPill from "../parts/StatusPill.svelte";

const notice = new Notice();
let items: AdminProject[] = $state.raw([]);

notice.run(async () => {
	items = (await adminApi.projects()).items;
});

function move(index: number, by: number) {
	const ids = items.map((item) => item.id);
	[ids[index], ids[index + by]] = [ids[index + by], ids[index]];
	notice.run(async () => {
		items = (await adminApi.reorderProjects(ids)).items;
	});
}
</script>

<PageHead title="作品" {notice}>
    <a href="/console/projects/new/" class="button-solid">新建作品</a>
</PageHead>
<div class="card-base p-3">
    {#each items as project, index (project.id)}
        <div class="flex items-center gap-1">
            <a href="/console/projects/{project.id}/" class="btn-plain !justify-start grow min-w-0 gap-3 min-h-14 px-3 py-2 rounded-lg">
                <span class="min-w-0">
                    <span class="block font-bold truncate">{project.title}</span>
                    <span class="block text-sm text-50 truncate">{project.summary}</span>
                </span>
                <span class="ml-auto"><StatusPill status={project.status} /></span>
            </a>
            <button type="button" aria-label="上移" disabled={index === 0 || notice.busy} class="btn-plain h-9 w-9 rounded-lg disabled:opacity-30" onclick={() => move(index, -1)}><Icon icon="material-symbols:keyboard-arrow-up-rounded" class="text-xl"></Icon></button>
            <button type="button" aria-label="下移" disabled={index === items.length - 1 || notice.busy} class="btn-plain h-9 w-9 rounded-lg disabled:opacity-30" onclick={() => move(index, 1)}><Icon icon="material-symbols:keyboard-arrow-down-rounded" class="text-xl"></Icon></button>
        </div>
    {:else}
        <p class="px-3 py-2 text-50">{notice.busy ? "读取中…" : "还没有作品。"}</p>
    {/each}
</div>
