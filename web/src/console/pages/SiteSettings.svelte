<script lang="ts">
import { adminApi } from "@utils/api-client";
import type {
	SectionKey,
	Site,
	SiteContent,
	SiteTranslation,
} from "@/types/api";
import { Notice } from "../notice.svelte";
import ImageField from "../parts/ImageField.svelte";
import LanguageTabs from "../parts/LanguageTabs.svelte";
import ListEditor from "../parts/ListEditor.svelte";
import PageHead from "../parts/PageHead.svelte";
import { router } from "../router.svelte";
import { fill, inLanguage, type Language } from "../translations";

const SECTIONS: { key: SectionKey; name: string }[] = [
	{ key: "works", name: "作品" },
	{ key: "sites", name: "其他网站" },
	{ key: "gallery", name: "图库，有图片时显示" },
	{ key: "articles", name: "文章" },
	{ key: "contact", name: "联系方式，位于页脚" },
];

const notice = new Notice();
let site: Site | null = $state(null);
let language: Language = $state("zh-CN");
const original = $derived(language === "zh-CN");
/** The big lines of the home page, as typed. */
const lines: Record<Language, string> = $state({
	"zh-CN": "",
	"zh-Hant": "",
	en: "",
});

const headingText = () => ({ label: "", intro: "" });
const contactText = () => ({ label: "" });
const linkText = () => ({ title: "", description: "" });
const siteText = (): SiteTranslation => ({
	bio: "",
	epitaph: "",
	heroLines: [],
	seoTitle: "",
	seoDescription: "",
	footerNote: "",
});

function show({ content, ...rest }: Site) {
	const sections = { ...content.sections };
	for (const { key } of SECTIONS) {
		sections[key] = fill(sections[key], headingText);
	}
	const filled = fill(content, siteText);
	site = {
		...rest,
		content: {
			...filled,
			sections,
			contacts: content.contacts.map((item) => fill(item, contactText)),
			sites: content.sites.map((item) => fill(item, linkText)),
		},
	};
	const text = (all: string[]) => all.join("\n");
	lines["zh-CN"] = text(content.heroLines);
	lines["zh-Hant"] = text(filled.translations["zh-Hant"].heroLines);
	lines.en = text(filled.translations.en.heroLines);
}

notice.run(async () => {
	show((await adminApi.site()).site);
});

/** Shows what stands in for a missing translation. */
const hint = (text: string) => (original ? undefined : text);

const changed = () => {
	router.unsaved = true;
};

function save(event: SubmitEvent) {
	event.preventDefault();
	notice.run(async () => {
		if (!site) return;
		const { bio, themeColor, content } = $state.snapshot(site) as Site;
		const typed = (text: string) =>
			text
				.split("\n")
				.map((line) => line.trim())
				.filter(Boolean);
		content.heroLines = typed(lines["zh-CN"]);
		for (const key of ["zh-Hant", "en"] as const) {
			const translation = content.translations?.[key];
			if (translation) translation.heroLines = typed(lines[key]);
		}
		show((await adminApi.saveSite({ bio, themeColor, content })).site);
		router.unsaved = false;
		return "已保存，网站几分钟内会更新。";
	});
}
</script>

<form class="contents" onsubmit={save} oninput={changed}>
    <PageHead title="站点设置" {notice}>
        <button type="submit" class="button-solid" disabled={notice.busy || !site}>保存</button>
    </PageHead>
    <LanguageTabs bind:language />
    {#if site}
        {const text = $derived(inLanguage(site.content, language))}
        {const about = $derived(original ? site : text)}
        <section class="card-base px-6 py-5 grid md:grid-cols-2 gap-4">
            <h2 class="title-mark md:col-span-2">个人资料</h2>
            {#if original}<label class="text-sm text-50">名字<input class="field" bind:value={site.content.name} maxlength="40" required></label>{/if}
            <label class="text-sm text-50">签名，显示在页脚<input class="field" bind:value={text.epitaph} placeholder={hint(site.content.epitaph)} maxlength="120"></label>
            <label class="text-sm text-50">简介，显示在首页名字下面，可以留空<textarea class="field" bind:value={about.bio} placeholder={hint(site.bio)} maxlength="320" rows="4"></textarea></label>
            <label class="text-sm text-50">首页的大字，每行一句，最多 8 行<textarea class="field" bind:value={lines[language]} placeholder={hint(lines["zh-CN"])} rows="4"></textarea></label>
            {#if original}<label class="text-sm text-50">GitHub 用户名，首页显示它的公开动态，可以留空<input class="field" bind:value={site.content.githubLogin} maxlength="39" autocapitalize="off" spellcheck="false"></label>{/if}
            {#if original}<ImageField onchange={changed} label="头像" bind:value={site.content.avatarUrl} />{/if}
        </section>
        <section class="card-base px-6 py-5 grid md:grid-cols-2 gap-4">
            <h2 class="title-mark md:col-span-2">搜索结果和分享卡片</h2>
            <label class="text-sm text-50">网站标题<input class="field" bind:value={text.seoTitle} placeholder={hint(site.content.seoTitle)} maxlength="80"></label>
            <label class="text-sm text-50">网站描述<input class="field" bind:value={text.seoDescription} placeholder={hint(site.content.seoDescription)} maxlength={original ? 200 : 300}></label>
            <label class="text-sm text-50 md:col-span-2">页脚附加文字，例如备案号<input class="field" bind:value={text.footerNote} placeholder={hint(site.content.footerNote)} maxlength="200"></label>
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">栏目标题</h2>
            {#each SECTIONS as { key, name } (key)}
                {const heading = $derived(inLanguage(site.content.sections[key], language))}
                <fieldset class="grid md:grid-cols-[1fr_2fr] gap-3 mt-3">
                    <legend class="font-medium text-75">{name}</legend>
                    <label class="text-sm text-50">标题<input class="field" bind:value={heading.label} placeholder={hint(site.content.sections[key].label)} maxlength="40" required={original}></label>
                    <label class="text-sm text-50">说明，可以留空<input class="field" bind:value={heading.intro} placeholder={hint(site.content.sections[key].intro)} maxlength="300"></label>
                </fieldset>
            {/each}
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">联系方式</h2>
            <ListEditor onchange={changed} bind:items={site.content.contacts} max={12} add="添加联系方式" fixed={!original} blank={() => fill({ label: "", value: "", href: "" }, contactText)}>
                {#snippet row(contact)}
                    {const shown = $derived(inLanguage(contact, language))}
                    <div class="grid md:grid-cols-3 gap-3">
                        <label class="text-sm text-50">名称<input class="field" bind:value={shown.label} placeholder={hint(contact.label)} maxlength="40" required={original}></label>
                        {#if original}
                        <label class="text-sm text-50">账号<input class="field" bind:value={contact.value} maxlength="120"></label>
                        <label class="text-sm text-50">链接，留空则显示复制按钮<input class="field" bind:value={contact.href} maxlength="300"></label>
                        {/if}
                    </div>
                {/snippet}
            </ListEditor>
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">其他网站</h2>
            <ListEditor onchange={changed} bind:items={site.content.sites} max={12} add="添加网站" fixed={!original} blank={() => fill({ title: "", description: "", url: "https://", imageUrl: "" }, linkText)}>
                {#snippet row(link)}
                    {const shown = $derived(inLanguage(link, language))}
                    <div class="grid md:grid-cols-2 gap-3">
                        <label class="text-sm text-50">名称<input class="field" bind:value={shown.title} placeholder={hint(link.title)} maxlength="80" required={original}></label>
                        {#if original}<label class="text-sm text-50">地址<input class="field" bind:value={link.url} maxlength="300" required></label>{/if}
                        <label class="text-sm text-50">一句话介绍<input class="field" bind:value={shown.description} placeholder={hint(link.description)} maxlength={original ? 200 : 300}></label>
                        {#if original}<ImageField onchange={changed} label="截图" bind:value={link.imageUrl} />{/if}
                    </div>
                {/snippet}
            </ListEditor>
        </section>
    {/if}
</form>
