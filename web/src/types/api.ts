// What the Rust API sends and accepts.

export type ArticleStatus = "draft" | "scheduled" | "published" | "archived";
export type WritingMode = "horizontal" | "vertical-rl";
export type ArticleLanguage = "zh-CN" | "zh-Hant";

export type RichDocument = {
	type: "doc";
	content?: Array<Record<string, unknown>>;
};

export type CursorPage<T> = { items: T[]; nextCursor: string | null };

export type Tag = { name: string; slug: string; count: number };

export type ArticleSummary = {
	id: string;
	slug: string;
	isPinned: boolean;
	title: string;
	summary: string;
	coverUrl: string | null;
	tags: string[];
	readingMinutes: number;
	wordCount: number;
	publishedAt: string;
	updatedAt: string;
	writingMode: WritingMode;
	contentLanguage: ArticleLanguage;
};

export type Article = ArticleSummary & { contentHtml: string };
export type ArticleLink = { slug: string; title: string };
export type ArchiveItem = ArticleLink & {
	publishedAt: string;
	tags: string[];
};

export type AdminArticleSummary = Omit<ArticleSummary, "publishedAt"> & {
	publishedAt: string | null;
	status: ArticleStatus;
	scheduledAt: string | null;
	createdAt: string;
	revision: number;
};
export type AdminArticle = AdminArticleSummary & { contentJson: RichDocument };

export type ArticleInput = {
	title: string;
	slug: string;
	isPinned: boolean;
	summary: string;
	coverUrl: string | null;
	tags: string[];
	contentJson: RichDocument;
	writingMode: WritingMode;
	contentLanguage: ArticleLanguage;
	revision?: number;
	checkpoint?: boolean;
	reason?: "manual" | "autosave";
};

export type ArticleRevision = {
	id: string;
	revision: number;
	reason: string;
	createdAt: string;
	title: string;
	summary: string;
};

export type TranslationInput = Pick<
	ArticleInput,
	"title" | "summary" | "contentJson"
>;

export type Comment = {
	id: string;
	parentId: string | null;
	nickname: string;
	body: string;
	status: "visible" | "hidden" | "deleted";
	createdAt: string;
	replies: Comment[];
};
export type AdminComment = Comment & {
	article: { id: string; slug: string; title: string };
};

export type VisitorStats = {
	uniqueVisitors: number;
	counted: boolean;
	since: string;
};

export type MediaItem = {
	id: string;
	url: string;
	width: number;
	height: number;
	mimeType: string;
	size: number;
	createdAt: string;
};

export type GalleryStatus = "draft" | "published" | "archived";
export type GalleryImage = {
	id: string;
	url: string;
	title: string;
	caption: string;
	alt: string;
	order: number;
	width: number;
	height: number;
	publishedAt: string | null;
};
export type AdminGalleryImage = GalleryImage & {
	mediaId: string;
	status: GalleryStatus;
};
export type GalleryInput = Pick<GalleryImage, "title" | "caption" | "alt">;

export type SectionKey =
	| "news"
	| "works"
	| "gallery"
	| "articles"
	| "sites"
	| "contact";
export type SectionHeading = { title: string; label: string; intro: string };
export type ContactItem = { label: string; value: string; href: string };
export type SiteLink = {
	title: string;
	description: string;
	url: string;
	imageUrl: string;
};
export type SiteContent = {
	name: string;
	epitaph: string;
	avatarUrl: string;
	heroLines: string[];
	seoTitle: string;
	seoDescription: string;
	sections: Record<SectionKey, SectionHeading>;
	contacts: ContactItem[];
	sites: SiteLink[];
	footerNote: string;
};
export type Site = {
	bio: string;
	themeColor: string;
	content: SiteContent;
	updatedAt: string;
};
export type SiteInfo = Site & { turnstileSiteKey: string | null };

export type Project = {
	id: string;
	slug: string;
	title: string;
	kicker: string;
	summary: string;
	stateLabel: string;
	coverUrl: string;
	repositoryUrl: string;
	facts: { value: string; label: string }[];
	stack: { name: string; detail: string }[];
	contentHtml: string;
	updatedAt: string;
};
export type AdminProject = Project & {
	status: "draft" | "published";
	contentJson: RichDocument;
};
export type ProjectInput = Omit<
	AdminProject,
	"id" | "contentHtml" | "updatedAt"
>;

export type AuthSession = {
	authenticated: boolean;
	user: { username: string; recoveryCodesLeft: number } | null;
};
export type SetupInfo = {
	username: string;
	totpSecret: string;
	totpUri: string;
};
export type AdminSession = {
	id: string;
	current: boolean;
	createdAt: string;
	lastSeenAt: string;
	expiresAt: string;
};
