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
/** The languages a text may be translated into. */
export type Translated = "zh-Hant" | "en";
export type Translations<T> = Record<Translated, T>;
/** Only the console gets to see translations; pages ask for one language. */
type WithTranslations<T> = { translations?: Partial<Translations<T>> };

export type HeadingText = { label: string; intro: string };
export type SectionHeading = HeadingText & {
	title: string;
} & WithTranslations<HeadingText>;
export type ContactText = { label: string };
export type ContactItem = ContactText & {
	value: string;
	href: string;
} & WithTranslations<ContactText>;
export type SiteLinkText = { title: string; description: string };
export type SiteLink = SiteLinkText & {
	url: string;
	imageUrl: string;
} & WithTranslations<SiteLinkText>;
export type SiteText = {
	epitaph: string;
	seoTitle: string;
	seoDescription: string;
	footerNote: string;
};
export type SiteTranslation = SiteText & { bio: string; heroLines: string[] };
export type SiteContent = SiteText & {
	name: string;
	avatarUrl: string;
	heroLines: string[];
	sections: Record<SectionKey, SectionHeading>;
	contacts: ContactItem[];
	sites: SiteLink[];
	/** Empty: the home page shows nothing of GitHub. */
	githubLogin: string;
} & WithTranslations<SiteTranslation>;
export type Site = {
	bio: string;
	themeColor: string;
	content: SiteContent;
	updatedAt: string;
};
export type SiteInfo = Site & { turnstileSiteKey: string | null };

export type Fact = { value: string; label: string };
export type StackItem = { name: string; detail: string };
export type ProjectText = {
	title: string;
	kicker: string;
	summary: string;
	stateLabel: string;
};
export type Project = ProjectText & {
	id: string;
	slug: string;
	coverUrl: string;
	repositoryUrl: string;
	facts: (Fact & WithTranslations<Fact>)[];
	stack: (StackItem & WithTranslations<StackItem>)[];
	contentHtml: string;
	updatedAt: string;
};
export type ProjectTranslation = ProjectText & { contentJson: RichDocument };
export type AdminProject = Project & {
	status: "draft" | "published";
	contentJson: RichDocument;
} & WithTranslations<ProjectTranslation>;
export type ProjectInput = Omit<
	AdminProject,
	"id" | "contentHtml" | "updatedAt"
>;

export type ServiceState = "up" | "down" | "unknown";
export type ServiceStatus = {
	name: string;
	state: ServiceState;
	/** From 0 to 1; `null` before the first check. */
	uptime: number | null;
	/** Only days with checks, the oldest first. */
	days: { date: string; checks: number; failures: number }[];
};
export type GithubActivity = {
	kind: "star" | "fork" | "create" | "push";
	/** Of a fork, the repository it was made from. */
	repo: string;
	url: string;
	at: string;
};
export type Status = {
	state: ServiceState | "partial";
	checkedAt: string | null;
	today: string;
	groups: { name: string; services: ServiceStatus[] }[];
	outages: {
		service: string;
		group: string;
		startedAt: string;
		endedAt: string | null;
	}[];
};
export type MonitorText = { name: string; group: string };
export type MonitorInput = MonitorText & {
	kind: "http" | "tcp" | "unit";
	target: string;
	expect: string;
	isPublic: boolean;
} & WithTranslations<MonitorText>;
export type AdminMonitor = MonitorInput & {
	id: string;
	state: ServiceState;
	checkedAt: string | null;
	latencyMs: number | null;
	error: string;
};

export type AuthSession = {
	authenticated: boolean;
	user: { username: string } | null;
};
export type SetupInfo = {
	username: string;
};
export type AdminSession = {
	id: string;
	current: boolean;
	createdAt: string;
	lastSeenAt: string;
	expiresAt: string;
};
