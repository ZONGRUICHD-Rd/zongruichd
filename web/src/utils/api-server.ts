// Reads the Rust API while a page is being rendered. Browsers use
// `api-client.ts` instead.
import type { Language } from "@/i18n";
import type {
	ArchiveItem,
	Article,
	ArticleLink,
	CursorPage,
	GalleryImage,
	GithubActivity,
	Project,
	Site,
	SiteInfo,
	Status,
	Tag,
} from "@/types/api";

const ORIGIN = process.env.ZR_API_ORIGIN ?? "http://127.0.0.1:18232";

/** Answers `null` for something that does not exist. */
async function read<T>(path: string): Promise<{ data: T; url: string } | null> {
	const response = await fetch(`${ORIGIN}/api/v1${path}`, {
		signal: AbortSignal.timeout(10_000),
	});
	if (response.status === 404) return null;
	if (!response.ok) throw new Error(`API ${path}: ${response.status}`);
	return { data: (await response.json()) as T, url: response.url };
}

async function need<T>(path: string): Promise<T> {
	const found = await read<T>(path);
	if (!found) throw new Error(`API ${path}: 404`);
	return found.data;
}

export async function getSite(language: Language): Promise<SiteInfo> {
	const { site, turnstileSiteKey } = await need<{
		site: Site;
		turnstileSiteKey: string | null;
	}>(`/site?lang=${language}`);
	return { ...site, turnstileSiteKey };
}

export async function getArchive() {
	return (await need<{ items: ArchiveItem[] }>("/archive")).items;
}

export async function getTags() {
	return (await need<{ items: Tag[] }>("/tags")).items;
}

export type ArticlePage = {
	article: Article;
	newer: ArticleLink | null;
	older: ArticleLink | null;
};

/** An old address leads to the article under its current one. */
export async function getArticle(slug: string) {
	return (
		(await read<ArticlePage>(`/articles/${encodeURIComponent(slug)}`))?.data ??
		null
	);
}

export async function getProjects(language: Language) {
	return (await need<{ items: Project[] }>(`/projects?lang=${language}`)).items;
}

export async function getProject(slug: string, language: Language) {
	return (
		(
			await read<{ project: Project }>(
				`/projects/${encodeURIComponent(slug)}?lang=${language}`,
			)
		)?.data.project ?? null
	);
}

export async function getStatus(language: Language) {
	return (await need<{ status: Status }>(`/status?lang=${language}`)).status;
}

export async function getGithubActivity() {
	return (await need<{ items: GithubActivity[] }>("/github")).items;
}

export async function getGallery() {
	const images: GalleryImage[] = [];
	let cursor: string | null = "";
	while (cursor !== null) {
		const page: CursorPage<GalleryImage> = await need(
			`/gallery?limit=100&cursor=${encodeURIComponent(cursor)}`,
		);
		images.push(...page.items);
		cursor = page.nextCursor;
	}
	return images;
}

export async function hasGallery() {
	const page = await need<CursorPage<GalleryImage>>("/gallery?limit=1");
	return page.items.length > 0;
}
