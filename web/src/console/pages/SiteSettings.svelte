<script lang="ts">
import { adminApi } from "@utils/api-client";
import type { SectionKey, Site } from "@/types/api";
import { Notice } from "../notice.svelte";
import ImageField from "../parts/ImageField.svelte";
import ListEditor from "../parts/ListEditor.svelte";
import PageHead from "../parts/PageHead.svelte";
import { router } from "../router.svelte";

const SECTIONS: { key: SectionKey; name: string }[] = [
	{ key: "works", name: "作品页" },
	{ key: "gallery", name: "图库页" },
	{ key: "contact", name: "关于页的联系方式" },
	{ key: "sites", name: "关于页的其他网站" },
];

const notice = new Notice();
let site: Site | null = $state(null);
let lines = $state("");

function show(next: Site) {
	site = next;
	lines = next.content.heroLines.join("\n");
}

notice.run(async () => {
	show((await adminApi.site()).site);
});

const changed = () => {
	router.unsaved = true;
};

function save(event: SubmitEvent) {
	event.preventDefault();
	notice.run(async () => {
		if (!site) return;
		const { bio, themeColor, content } = $state.snapshot(site) as Site;
		const all = lines.split("\n").map((line) => line.trim());
		content.heroLines = all.filter(Boolean);
		show((await adminApi.saveSite({ bio, themeColor, content })).site);
		router.unsaved = false;
		return "已保存。公开页面最多几分钟后更新。";
	});
}
</script>

<form class="contents" onsubmit={save} oninput={changed}>
    <PageHead title="站点设置" {notice}>
        <button type="submit" class="button-solid" disabled={notice.busy || !site}>保存</button>
    </PageHead>
    {#if site}
        <section class="card-base px-6 py-5 grid md:grid-cols-2 gap-4">
            <h2 class="title-mark md:col-span-2">个人资料</h2>
            <label class="text-sm text-50">名字<input class="field" bind:value={site.content.name} maxlength="40" required></label>
            <label class="text-sm text-50">签名，显示在头像下面<input class="field" bind:value={site.content.epitaph} maxlength="120"></label>
            <label class="text-sm text-50">简介，显示在关于页<textarea class="field" bind:value={site.bio} maxlength="320" rows="4" required></textarea></label>
            <label class="text-sm text-50">关于页的几句话，每行一句，最多 8 行<textarea class="field" bind:value={lines} rows="4"></textarea></label>
            <ImageField onchange={changed} label="头像" bind:value={site.content.avatarUrl} />
            <label class="text-sm text-50">主题色，整站配色取它的色相<input class="field !h-11 !p-1 max-w-32" type="color" bind:value={site.themeColor}></label>
        </section>
        <section class="card-base px-6 py-5 grid md:grid-cols-2 gap-4">
            <h2 class="title-mark md:col-span-2">搜索引擎和分享</h2>
            <label class="text-sm text-50">网站标题<input class="field" bind:value={site.content.seoTitle} maxlength="80"></label>
            <label class="text-sm text-50">网站描述<input class="field" bind:value={site.content.seoDescription} maxlength="200"></label>
            <label class="text-sm text-50 md:col-span-2">页脚附加文字，例如备案号<input class="field" bind:value={site.content.footerNote} maxlength="200"></label>
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">栏目标题</h2>
            {#each SECTIONS as { key, name } (key)}
                <fieldset class="grid md:grid-cols-[1fr_2fr] gap-3 mt-3">
                    <legend class="font-medium text-75">{name}</legend>
                    <label class="text-sm text-50">标题<input class="field" bind:value={site.content.sections[key].label} maxlength="40" required></label>
                    <label class="text-sm text-50">说明，可以留空<input class="field" bind:value={site.content.sections[key].intro} maxlength="300"></label>
                </fieldset>
            {/each}
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">联系方式</h2>
            <ListEditor onchange={changed} bind:items={site.content.contacts} max={12} add="添加联系方式" blank={() => ({ label: "", value: "", href: "" })}>
                {#snippet row(contact)}
                    <div class="grid md:grid-cols-3 gap-3">
                        <label class="text-sm text-50">名称<input class="field" bind:value={contact.label} maxlength="40" required></label>
                        <label class="text-sm text-50">账号<input class="field" bind:value={contact.value} maxlength="120"></label>
                        <label class="text-sm text-50">链接，有链接的会显示在头像下面<input class="field" bind:value={contact.href} maxlength="300"></label>
                    </div>
                {/snippet}
            </ListEditor>
        </section>
        <section class="card-base px-6 py-5">
            <h2 class="title-mark mb-3">其他网站</h2>
            <ListEditor onchange={changed} bind:items={site.content.sites} max={12} add="添加网站" blank={() => ({ title: "", description: "", url: "https://", imageUrl: "" })}>
                {#snippet row(link)}
                    <div class="grid md:grid-cols-2 gap-3">
                        <label class="text-sm text-50">名称<input class="field" bind:value={link.title} maxlength="80" required></label>
                        <label class="text-sm text-50">地址<input class="field" bind:value={link.url} maxlength="300" required></label>
                        <label class="text-sm text-50">一句话介绍<input class="field" bind:value={link.description} maxlength="200"></label>
                        <ImageField onchange={changed} label="截图" bind:value={link.imageUrl} />
                    </div>
                {/snippet}
            </ListEditor>
        </section>
    {/if}
</form>
