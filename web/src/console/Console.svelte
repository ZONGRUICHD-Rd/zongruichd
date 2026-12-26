<script lang="ts">
import LightDarkSwitch from "@components/LightDarkSwitch.svelte";
import Icon from "@iconify/svelte";
import { authApi } from "@utils/api-client";
import { onMount } from "svelte";
import type { AuthSession } from "@/types/api";
import ArticleEditor from "./pages/ArticleEditor.svelte";
import Articles from "./pages/Articles.svelte";
import Comments from "./pages/Comments.svelte";
import Dashboard from "./pages/Dashboard.svelte";
import Gallery from "./pages/Gallery.svelte";
import Login from "./pages/Login.svelte";
import Media from "./pages/Media.svelte";
import ProjectEditor from "./pages/ProjectEditor.svelte";
import Projects from "./pages/Projects.svelte";
import Security from "./pages/Security.svelte";
import Setup from "./pages/Setup.svelte";
import SiteSettings from "./pages/SiteSettings.svelte";
import { router } from "./router.svelte";

const links = [
	{
		name: "概览",
		path: "/console/",
		icon: "material-symbols:dashboard-outline-rounded",
	},
	{
		name: "文章",
		path: "/console/articles/",
		icon: "material-symbols:article-outline-rounded",
	},
	{
		name: "作品",
		path: "/console/projects/",
		icon: "material-symbols:deployed-code-outline",
	},
	{
		name: "图库",
		path: "/console/gallery/",
		icon: "material-symbols:photo-library-outline-rounded",
	},
	{
		name: "评论",
		path: "/console/comments/",
		icon: "material-symbols:chat-outline-rounded",
	},
	{
		name: "媒体库",
		path: "/console/media/",
		icon: "material-symbols:folder-open-outline-rounded",
	},
	{
		name: "站点设置",
		path: "/console/site/",
		icon: "material-symbols:tune-rounded",
	},
	{
		name: "账号安全",
		path: "/console/security/",
		icon: "material-symbols:shield-lock-outline",
	},
];

let session = $state<AuthSession | null>(null);
let problem = $state("");
// Once signed in, the page stays behind the sign-in form when the session
// ends, so that nothing typed is lost.
let started = $state(false);

const parts = $derived(router.path.split("/").filter(Boolean).slice(1));
const signedIn = $derived(session?.authenticated ?? false);

function isCurrent(path: string) {
	if (path === "/console/") return parts.length === 0;
	return router.path.startsWith(path);
}

async function refresh() {
	try {
		session = await authApi.session();
		problem = "";
		if (session.authenticated) started = true;
	} catch (error) {
		problem = (error as Error).message;
	}
}

onMount(() => {
	refresh();
	const signedOut = () => {
		if (session) session.authenticated = false;
	};
	addEventListener("zr:signed-out", signedOut);
	// swup would replace a page that is not its own.
	window.swup?.destroy?.();
	const stopSwup = () => window.swup?.destroy?.();
	document.addEventListener("swup:enable", stopSwup);
	return () => {
		removeEventListener("zr:signed-out", signedOut);
		document.removeEventListener("swup:enable", stopSwup);
	};
});

function follow(event: MouseEvent) {
	const link = (event.target as Element).closest("a");
	const plain = !event.ctrlKey && !event.metaKey && !event.shiftKey;
	if (!link || link.target || event.button !== 0 || !plain) return;
	if (!link.pathname.startsWith("/console/")) return;
	event.preventDefault();
	router.go(link.pathname);
}

async function signOut() {
	if (router.unsaved && !confirm("还有没保存的修改，确定退出吗？")) return;
	await authApi.logout().catch(() => {});
	router.unsaved = false;
	location.assign("/console/");
}
</script>

{#snippet page()}
    {#if parts.length === 0}<Dashboard recoveryCodesLeft={session?.user?.recoveryCodesLeft ?? 0} />
    {:else if parts[0] === "articles" && parts[1]}<ArticleEditor id={parts[1] === "new" ? null : parts[1]} />
    {:else if parts[0] === "articles"}<Articles />
    {:else if parts[0] === "projects" && parts[1]}<ProjectEditor id={parts[1] === "new" ? null : parts[1]} />
    {:else if parts[0] === "projects"}<Projects />
    {:else if parts[0] === "gallery"}<Gallery />
    {:else if parts[0] === "comments"}<Comments />
    {:else if parts[0] === "media"}<Media />
    {:else if parts[0] === "site"}<SiteSettings />
    {:else if parts[0] === "security"}<Security user={session?.user ?? null} onchange={refresh} />
    {:else}<div class="card-base px-6 py-5 text-75">没有这个后台页面。</div>
    {/if}
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div data-no-swup onclick={follow}>
    {#if parts[0] === "setup"}
        <Setup />
    {:else}
        {#if started}
            <div hidden={!signedIn} class="max-w-[var(--page-width)] mx-auto md:p-4 grid lg:grid-cols-[15rem_minmax(0,1fr)] gap-4 items-start">
                <aside class="card-base p-3 lg:sticky lg:top-4">
                    <div class="flex items-center justify-between pl-3 mb-2">
                        <span class="font-bold text-[var(--primary)]">后台</span>
                        <LightDarkSwitch />
                    </div>
                    <nav class="flex flex-wrap lg:flex-col gap-1">
                        {#each links as link (link.path)}
                            <a href={link.path} aria-current={isCurrent(link.path) ? "page" : undefined}
                               class="btn-plain !justify-start h-10 px-3 gap-3 rounded-lg font-medium aria-[current]:bg-[var(--btn-plain-bg-hover)] aria-[current]:text-[var(--primary)]">
                                <Icon icon={link.icon} class="text-xl"></Icon>{link.name}
                            </a>
                        {/each}
                    </nav>
                    <div class="flex flex-wrap lg:flex-col gap-1 mt-2 pt-2 border-t border-dashed border-[var(--line-divider)]">
                        <a href="/" target="_blank" class="btn-plain !justify-start h-10 px-3 gap-3 rounded-lg font-medium">
                            <Icon icon="material-symbols:open-in-new-rounded" class="text-xl"></Icon>查看网站
                        </a>
                        <button type="button" onclick={signOut} class="btn-plain !justify-start h-10 px-3 gap-3 rounded-lg font-medium">
                            <Icon icon="material-symbols:logout-rounded" class="text-xl"></Icon>退出登录
                        </button>
                    </div>
                </aside>
                <main class="flex flex-col gap-4 min-w-0">
                    {#key router.visit}{@render page()}{/key}
                </main>
            </div>
        {/if}
        {#if session && !signedIn}<Login onlogin={refresh} />{/if}
        {#if problem}
            <div class="card-base max-w-md mx-auto mt-24 p-8 text-75">
                <p class="mb-4">{problem}</p>
                <button type="button" class="button" onclick={refresh}>再试一次</button>
            </div>
        {/if}
    {/if}
</div>
