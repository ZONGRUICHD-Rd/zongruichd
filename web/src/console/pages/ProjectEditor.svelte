<script lang="ts">
import { adminApi } from "@utils/api-client";
import type {
	AdminProject,
	ProjectInput,
	ProjectTranslation,
	RichDocument,
} from "@/types/api";
import { toSlug } from "../labels";
import { Notice } from "../notice.svelte";
import ImageField from "../parts/ImageField.svelte";
import LanguageTabs from "../parts/LanguageTabs.svelte";
import ListEditor from "../parts/ListEditor.svelte";
import PageHead from "../parts/PageHead.svelte";
import RichEditor from "../parts/RichEditor.svelte";
import StatusPill from "../parts/StatusPill.svelte";
import { router } from "../router.svelte";
import { fill, inLanguage, type Language } from "../translations";

let { id }: { id: string | null } = $props();

const notice = new Notice();
let ready = $state(false);
let savedId: string | null = $state(null);
let savedSlug = $state("");
let language: Language = $state("zh-CN");
const original = $derived(language === "zh-CN");

const emptyDocument = (): RichDocument => ({
	type: "doc",
	content: [{ type: "paragraph" }],
});
/** What the editor holds in each language. */
let contents: Record<Language, RichDocument> = $state.raw({
	"zh-CN": emptyDocument(),
	"zh-Hant": emptyDocument(),
	en: emptyDocument(),
});

const projectText = (): ProjectTranslation => ({
	title: "",
	kicker: "",
	summary: "",
	stateLabel: "",
	contentJson: emptyDocument(),
});
const factText = () => ({ value: "", label: "" });
const stackText = () => ({ name: "", detail: "" });

let form: Omit<ProjectInput, "contentJson"> = $state({
	translations: { "zh-Hant": projectText(), en: projectText() },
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

function show(project: AdminProject) {
	savedId = project.id;
	savedSlug = project.slug;
	const { slug, title, kicker, summary, stateLabel, status } = project;
	const { coverUrl, repositoryUrl } = project;
	form = {
		slug,
		title,
		kicker,
		summary,
		stateLabel,
		coverUrl,
		repositoryUrl,
		facts: project.facts.map((fact) => fill(fact, factText)),
		stack: project.stack.map((item) => fill(item, stackText)),
		status,
		translations: fill(project, projectText).translations,
	};
}

notice.run(async () => {
	if (id) {
		const { project } = await adminApi.project(id);
		show(project);
		contents = {
			"zh-CN": project.contentJson,
			"zh-Hant": form.translations?.["zh-Hant"]?.contentJson ?? emptyDocument(),
			en: form.translations?.en?.contentJson ?? emptyDocument(),
		};
	}
	ready = true;
});

/** Shows what stands in for a missing translation. */
const hint = (text: string) => (original ? undefined : text);

const changed = () => {
	router.unsaved = true;
};

function save(status: ProjectInput["status"]) {
	return notice.run(async () => {
		const body = {
			...($state.snapshot(form) as typeof form),
			status,
			contentJson: contents["zh-CN"],
		};
		for (const key of ["zh-Hant", "en"] as const) {
			const translation = body.translations?.[key];
			if (translation) translation.contentJson = contents[key];
		}
		const { project } = await adminApi.saveProject(savedId, body);
		show(project);
		router.unsaved = false;
		router.rename(`/console/projects/${project.id}/`);
		return project.status === "published"
			? "已保存并公开。"
			: "已存为草稿，尚未公开。";
	});
}

function remove() {
	const target = savedId;
	if (!target || !confirm(`删除「${form.title}」？删除后无法恢复。`)) return;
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
    <LanguageTabs bind:language />
    {#if ready}
        {const text = $derived(inLanguage(form, language))}
        <section class="card-base px-6 py-5 grid md:grid-cols-2 gap-4">
            <label class="text-sm text-50">名称<input class="field" bind:value={text.title} placeholder={hint(form.title)} maxlength="200" required={original}></label>
            {#if original}<label class="text-sm text-50">链接名，会出现在网址里，只用小写字母、数字和连字符
                <input class="field" value={form.slug} maxlength="160" required oninput={(event) => { form.slug = event.currentTarget.value = toSlug(event.currentTarget.value); }}>
            </label>{/if}
            <label class="text-sm text-50">分类，例如「机器人固件」<input class="field" bind:value={text.kicker} placeholder={hint(form.kicker)} maxlength="120"></label>
            <label class="text-sm text-50">进度，例如「进行中」<input class="field" bind:value={text.stateLabel} placeholder={hint(form.stateLabel)} maxlength="120"></label>
            <label class="text-sm text-50 md:col-span-2">一句话介绍<textarea class="field" bind:value={text.summary} placeholder={hint(form.summary)} maxlength="500" rows="2"></textarea></label>
            {#if original}
            <label class="text-sm text-50">代码仓库地址<input class="field" bind:value={form.repositoryUrl} maxlength="500"></label>
            <ImageField onchange={changed} label="封面" bind:value={form.coverUrl} />
            {/if}
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">关键数字</h2>
            <ListEditor onchange={changed} bind:items={form.facts} max={6} add="添加数字" fixed={!original} blank={() => fill(factText(), factText)}>
                {#snippet row(fact)}
                    {const shown = $derived(inLanguage(fact, language))}
                    <div class="grid md:grid-cols-2 gap-3">
                        <label class="text-sm text-50">数值<input class="field" bind:value={shown.value} placeholder={hint(fact.value)} maxlength="40" required={original}></label>
                        <label class="text-sm text-50">说明<input class="field" bind:value={shown.label} placeholder={hint(fact.label)} maxlength="60" required={original}></label>
                    </div>
                {/snippet}
            </ListEditor>
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">技术栈</h2>
            <ListEditor onchange={changed} bind:items={form.stack} max={12} add="添加一项" fixed={!original} blank={() => fill(stackText(), stackText)}>
                {#snippet row(item)}
                    {const shown = $derived(inLanguage(item, language))}
                    <div class="grid md:grid-cols-[1fr_2fr] gap-3">
                        <label class="text-sm text-50">名称<input class="field" bind:value={shown.name} placeholder={hint(item.name)} maxlength="60" required={original}></label>
                        <label class="text-sm text-50">说明<input class="field" bind:value={shown.detail} placeholder={hint(item.detail)} maxlength="300"></label>
                    </div>
                {/snippet}
            </ListEditor>
        </section>
    {/if}
</form>
{#if ready}
    <section class="card-base !overflow-visible px-6 md:px-9 py-5">
        <h2 class="title-mark mb-3">正文</h2>
        {#key language}
            <RichEditor content={contents[language]} onchange={(next) => { contents = { ...contents, [language]: next }; changed(); }} />
        {/key}
    </section>
    {#if savedId}
        <section class="card-base px-6 py-5 flex items-center justify-between gap-4 text-75">
            删除后无法恢复。
            <button type="button" class="button !text-[var(--danger)]" disabled={notice.busy} onclick={remove}>删除这个作品</button>
        </section>
    {/if}
{/if}
