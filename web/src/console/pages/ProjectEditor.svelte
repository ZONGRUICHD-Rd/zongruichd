<script lang="ts">
import { adminApi } from "@utils/api-client";
import type { AdminProject, ProjectInput, RichDocument } from "@/types/api";
import { toSlug } from "../labels";
import { Notice } from "../notice.svelte";
import ImageField from "../parts/ImageField.svelte";
import ListEditor from "../parts/ListEditor.svelte";
import PageHead from "../parts/PageHead.svelte";
import RichEditor from "../parts/RichEditor.svelte";
import StatusPill from "../parts/StatusPill.svelte";
import { router } from "../router.svelte";

let { id }: { id: string | null } = $props();

const notice = new Notice();
let ready = $state(false);
let savedId: string | null = $state(null);
let savedSlug = $state("");
let content: RichDocument = $state.raw({
	type: "doc",
	content: [{ type: "paragraph" }],
});
let form: Omit<ProjectInput, "contentJson"> = $state({
	slug: "",
	title: "",
	kicker: "",
	summary: "",
	stateLabel: "",
	coverUrl: "",
	repositoryUrl: "",
	facts: [],
	stack: [],
	status: "draft",
});

function fill(project: AdminProject) {
	savedId = project.id;
	savedSlug = project.slug;
	const { slug, title, kicker, summary, stateLabel, status } = project;
	const { coverUrl, repositoryUrl, facts, stack } = project;
	form = {
		slug,
		title,
		kicker,
		summary,
		stateLabel,
		coverUrl,
		repositoryUrl,
		facts,
		stack,
		status,
	};
}

notice.run(async () => {
	if (id) {
		const { project } = await adminApi.project(id);
		content = project.contentJson;
		fill(project);
	}
	ready = true;
});

const changed = () => {
	router.unsaved = true;
};

function save(status: ProjectInput["status"]) {
	return notice.run(async () => {
		const body = { ...$state.snapshot(form), status, contentJson: content };
		const { project } = await adminApi.saveProject(savedId, body);
		fill(project);
		router.unsaved = false;
		router.rename(`/console/projects/${project.id}/`);
		return project.status === "published" ? "已保存并公开。" : "已保存为草稿。";
	});
}

function remove() {
	const target = savedId;
	if (!target || !confirm(`删除「${form.title}」？删除后不能恢复。`)) return;
	notice.run(async () => {
		await adminApi.deleteProject(target);
		router.unsaved = false;
		router.go("/console/projects/");
	});
}
</script>

<form class="contents" oninput={changed} onsubmit={(event) => { event.preventDefault(); save(form.status); }}>
    <PageHead title={id ? "编辑作品" : "新建作品"} {notice}>
        <StatusPill status={form.status} />
        {#if form.status === "published"}
            <a href="/projects/{savedSlug}/" target="_blank" class="button">打开页面</a>
            <button type="button" class="button" disabled={notice.busy} onclick={() => save("draft")}>转为草稿</button>
            <button type="submit" class="button-solid" disabled={notice.busy || !ready}>保存</button>
        {:else}
            <button type="submit" class="button" disabled={notice.busy || !ready}>保存草稿</button>
            <button type="button" class="button-solid" disabled={notice.busy || !ready} onclick={() => save("published")}>公开</button>
        {/if}
    </PageHead>
    {#if ready}
        <section class="card-base px-6 py-5 grid md:grid-cols-2 gap-4">
            <label class="text-sm text-50">名称<input class="field" bind:value={form.title} maxlength="200" required></label>
            <label class="text-sm text-50">链接名，只用小写字母、数字和连字符
                <input class="field" value={form.slug} maxlength="160" required oninput={(event) => { form.slug = event.currentTarget.value = toSlug(event.currentTarget.value); }}>
            </label>
            <label class="text-sm text-50">分类，例如「嵌入式」<input class="field" bind:value={form.kicker} maxlength="120"></label>
            <label class="text-sm text-50">状态，例如「实验阶段」<input class="field" bind:value={form.stateLabel} maxlength="120"></label>
            <label class="text-sm text-50 md:col-span-2">一句话介绍<textarea class="field" bind:value={form.summary} maxlength="500" rows="2"></textarea></label>
            <label class="text-sm text-50">代码仓库地址<input class="field" bind:value={form.repositoryUrl} maxlength="500"></label>
            <ImageField onchange={changed} label="封面" bind:value={form.coverUrl} />
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">关键数字</h2>
            <ListEditor onchange={changed} bind:items={form.facts} max={6} add="添加数字" blank={() => ({ value: "", label: "" })}>
                {#snippet row(fact)}
                    <div class="grid md:grid-cols-2 gap-3">
                        <label class="text-sm text-50">数值<input class="field" bind:value={fact.value} maxlength="40" required></label>
                        <label class="text-sm text-50">说明<input class="field" bind:value={fact.label} maxlength="60" required></label>
                    </div>
                {/snippet}
            </ListEditor>
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">技术栈</h2>
            <ListEditor onchange={changed} bind:items={form.stack} max={12} add="添加一项" blank={() => ({ name: "", detail: "" })}>
                {#snippet row(item)}
                    <div class="grid md:grid-cols-[1fr_2fr] gap-3">
                        <label class="text-sm text-50">名称<input class="field" bind:value={item.name} maxlength="60" required></label>
                        <label class="text-sm text-50">说明<input class="field" bind:value={item.detail} maxlength="300"></label>
                    </div>
                {/snippet}
            </ListEditor>
        </section>
    {/if}
</form>
{#if ready}
    <section class="card-base !overflow-visible px-6 md:px-9 py-5">
        <h2 class="title-mark mb-3">正文</h2>
        <RichEditor {content} onchange={(next) => { content = next; changed(); }} />
    </section>
    {#if savedId}
        <section class="card-base px-6 py-5 flex items-center justify-between gap-4 text-75">
            删除后不能恢复。
            <button type="button" class="button !text-red-600 dark:!text-red-400" disabled={notice.busy} onclick={remove}>删除这个作品</button>
        </section>
    {/if}
{/if}
