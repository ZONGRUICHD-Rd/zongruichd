// Calls the API from the browser: search, comments, statistics and the console.
import { text } from "@/i18n/client";
import type {
	AdminArticle,
	AdminArticleSummary,
	AdminComment,
	AdminGalleryImage,
	AdminMonitor,
	AdminProject,
	AdminSession,
	ArticleInput,
	ArticleRevision,
	ArticleSummary,
	AuthSession,
	Comment,
	CursorPage,
	GalleryInput,
	GalleryStatus,
	MediaItem,
	MonitorInput,
	ProjectInput,
	SetupInfo,
	Site,
	SiteContent,
	TranslationInput,
	VisitorStats,
} from "@/types/api";

export class ApiError extends Error {
	status: number;
	constructor(message: string, status: number) {
		super(message);
		this.name = "ApiError";
		this.status = status;
	}
}

const messages: Record<string, string> = {
	revision_conflict: "这篇文章已在别处改过",
	"session expired": "登录已过期，请重新登录",
	"administrator login required": "请先登录",
	"comment rate limit exceeded": text.tooManyComments,
	"request body is too large": text.tooLarge,
	"Turnstile verification failed": text.challengeRejected,
	"Turnstile verification is temporarily unavailable":
		text.challengeUnavailable,
	"cannot reply to a hidden comment": text.replyGone,
	"replies may target only a top-level comment in this article": text.replyGone,
	"slug is already in use": "此链接名已被使用",
	"media is used as an article cover": "图片正用作文章封面，无法删除",
	"media is used in article content": "图片正用于文章，无法删除",
	"media is used in a project": "图片正用于作品，无法删除",
	"media is used in the public gallery": "图片仍在图库中，无法删除",
	"media is used in the site settings": "图片正用于站点设置，无法删除",
	"media is already in the gallery": "图库中已有这张图片",
	"DeepSeek translation is not configured": "服务器尚未设置 DeepSeek 密钥",
};

function messageFrom(detail: unknown, status: number): string {
	if (typeof detail === "string") return messages[detail] ?? detail;
	if (Array.isArray(detail) && detail.length > 0) {
		const { loc, msg } = detail[0] as { loc?: string[]; msg?: string };
		const field = loc?.slice(1).join(".");
		return field ? `${field}：${msg}` : (msg ?? "格式有误");
	}
	if (detail && typeof detail === "object" && "code" in detail) {
		const code = String(detail.code);
		return messages[code] ?? code;
	}
	if (status >= 500) return text.serverError;
	return text.requestFailed(status);
}

function csrfToken() {
	const pair = document.cookie
		.split("; ")
		.find((cookie) => cookie.startsWith("zr_csrf="));
	return pair?.slice("zr_csrf=".length) ?? "";
}

async function request<T>(
	path: string,
	method = "GET",
	body?: unknown,
): Promise<T> {
	const headers = new Headers();
	const isForm = body instanceof FormData;
	if (body !== undefined && !isForm) {
		headers.set("Content-Type", "application/json");
	}
	if (method !== "GET" && csrfToken()) {
		headers.set("X-CSRF-Token", csrfToken());
	}
	let response: Response;
	try {
		response = await fetch(`/api/v1${path}`, {
			method,
			headers,
			body: isForm || body === undefined ? body : JSON.stringify(body),
		});
	} catch {
		throw new ApiError(text.offline, 0);
	}
	if (!response.ok) {
		if (response.status === 401 && path.startsWith("/admin")) {
			dispatchEvent(new Event("zr:signed-out"));
		}
		// A proxy in between may answer with something other than JSON.
		const reply = await response.json().catch(() => null);
		throw new ApiError(
			messageFrom(reply?.detail, response.status),
			response.status,
		);
	}
	return response.status === 204 ? (undefined as T) : response.json();
}

function query(params: Record<string, string | number | null | undefined>) {
	const search = new URLSearchParams();
	for (const [key, value] of Object.entries(params)) {
		if (value !== undefined && value !== null && value !== "") {
			search.set(key, String(value));
		}
	}
	return `?${search}`;
}

const id = encodeURIComponent;
type Cursor = string | null;
type Reply<K extends string, T> = Promise<Record<K, T>>;

export const publicApi = {
	search: (q: string) =>
		request<CursorPage<ArticleSummary>>(`/articles${query({ q, limit: 8 })}`),
	comments: (slug: string, cursor: Cursor) =>
		request<CursorPage<Comment>>(
			`/articles/${id(slug)}/comments${query({ cursor, limit: 40 })}`,
		),
	postComment: (
		slug: string,
		body: {
			nickname: string;
			body: string;
			parentId?: string;
			turnstileToken: string;
		},
	): Reply<"comment", Comment> =>
		request(`/articles/${id(slug)}/comments`, "POST", body),
	visitSite: () => request<VisitorStats>("/stats/site", "POST"),
	siteStats: () => request<VisitorStats>("/stats/site"),
	visitArticle: (slug: string) =>
		request<VisitorStats>(`/stats/articles/${id(slug)}`, "POST"),
};

export const authApi = {
	session: () => request<AuthSession>("/auth/session"),
	login: (body: { username: string; password: string }) =>
		request<void>("/auth/login", "POST", body),
	logout: () => request<void>("/auth/logout", "POST"),
	setupStart: (token: string) =>
		request<SetupInfo>("/auth/setup/start", "POST", { token }),
	setupFinish: (body: { token: string; password: string }) =>
		request<void>("/auth/setup/finish", "POST", body),
	changePassword: (body: { currentPassword: string; newPassword: string }) =>
		request<void>("/auth/password", "POST", body),
	sessions: (): Reply<"items", AdminSession[]> => request("/auth/sessions"),
	endOtherSessions: () => request<void>("/auth/sessions/revoke-others", "POST"),
};

export const adminApi = {
	site: (): Reply<"site", Site> => request("/admin/site"),
	saveSite: (body: {
		bio: string;
		themeColor: string;
		content: SiteContent;
	}): Reply<"site", Site> => request("/admin/site", "PUT", body),

	articles: (status: string, cursor: Cursor) =>
		request<CursorPage<AdminArticleSummary>>(
			`/admin/articles${query({ status, cursor, limit: 50 })}`,
		),
	article: (articleId: string): Reply<"article", AdminArticle> =>
		request(`/admin/articles/${id(articleId)}`),
	createArticle: (body: ArticleInput): Reply<"article", AdminArticle> =>
		request("/admin/articles", "POST", body),
	updateArticle: (
		articleId: string,
		body: ArticleInput,
	): Reply<"article", AdminArticle> =>
		request(`/admin/articles/${id(articleId)}`, "PATCH", body),
	moveArticle: (
		articleId: string,
		action: "publish" | "unpublish" | "archive",
		revision: number,
	): Reply<"article", AdminArticle> =>
		request(`/admin/articles/${id(articleId)}/${action}`, "POST", { revision }),
	scheduleArticle: (
		articleId: string,
		revision: number,
		scheduledAt: string,
	): Reply<"article", AdminArticle> =>
		request(`/admin/articles/${id(articleId)}/schedule`, "POST", {
			revision,
			scheduledAt,
		}),
	revisions: (articleId: string): Reply<"items", ArticleRevision[]> =>
		request(`/admin/articles/${id(articleId)}/revisions`),
	restoreRevision: (
		articleId: string,
		stored: number,
		revision: number,
	): Reply<"article", AdminArticle> =>
		request(
			`/admin/articles/${id(articleId)}/revisions/${stored}/restore`,
			"POST",
			{ revision },
		),
	translate: (body: TranslationInput) =>
		request<TranslationInput>("/admin/translate/traditional", "POST", body),

	projects: (): Reply<"items", AdminProject[]> => request("/admin/projects"),
	project: (projectId: string): Reply<"project", AdminProject> =>
		request(`/admin/projects/${id(projectId)}`),
	saveProject: (
		projectId: string | null,
		body: ProjectInput,
	): Reply<"project", AdminProject> =>
		projectId
			? request(`/admin/projects/${id(projectId)}`, "PUT", body)
			: request("/admin/projects", "POST", body),
	deleteProject: (projectId: string) =>
		request<void>(`/admin/projects/${id(projectId)}`, "DELETE"),
	reorderProjects: (orderedIds: string[]): Reply<"items", AdminProject[]> =>
		request("/admin/projects/reorder", "POST", { orderedIds }),

	monitors: (): Reply<"items", AdminMonitor[]> => request("/admin/monitors"),
	saveMonitor: (
		monitorId: string | null,
		body: MonitorInput,
	): Reply<"monitor", AdminMonitor> =>
		monitorId
			? request(`/admin/monitors/${id(monitorId)}`, "PUT", body)
			: request("/admin/monitors", "POST", body),
	deleteMonitor: (monitorId: string) =>
		request<void>(`/admin/monitors/${id(monitorId)}`, "DELETE"),
	reorderMonitors: (orderedIds: string[]): Reply<"items", AdminMonitor[]> =>
		request("/admin/monitors/reorder", "POST", { orderedIds }),

	media: (cursor: Cursor) =>
		request<CursorPage<MediaItem>>(
			`/admin/media${query({ cursor, limit: 30 })}`,
		),
	upload: (file: File, keepSize = true): Reply<"media", MediaItem> => {
		const form = new FormData();
		form.set("preserveOriginalDimensions", String(keepSize));
		form.set("file", file);
		return request("/admin/media", "POST", form);
	},
	deleteMedia: (mediaId: string) =>
		request<void>(`/admin/media/${id(mediaId)}`, "DELETE"),

	comments: (status: string, cursor: Cursor) =>
		request<CursorPage<AdminComment>>(
			`/admin/comments${query({ status, cursor, limit: 50 })}`,
		),
	moderateComment: (
		commentId: string,
		action: "hide" | "restore" | "delete",
	): Reply<"comment", AdminComment> =>
		request(`/admin/comments/${id(commentId)}/${action}`, "POST"),

	gallery: (status: GalleryStatus | "", cursor: Cursor) =>
		request<CursorPage<AdminGalleryImage>>(
			`/admin/gallery${query({ status, cursor, limit: 100 })}`,
		),
	uploadToGallery: (
		file: File,
		input: GalleryInput,
		keepSize: boolean,
	): Reply<"image", AdminGalleryImage> => {
		const form = new FormData();
		for (const [key, value] of Object.entries(input)) form.set(key, value);
		form.set("preserveOriginalDimensions", String(keepSize));
		form.set("file", file);
		return request("/admin/gallery/upload", "POST", form);
	},
	updateGalleryImage: (
		imageId: string,
		input: GalleryInput,
	): Reply<"image", AdminGalleryImage> =>
		request(`/admin/gallery/${id(imageId)}`, "PATCH", input),
	moveGalleryImage: (
		imageId: string,
		action: "publish" | "archive",
	): Reply<"image", AdminGalleryImage> =>
		request(`/admin/gallery/${id(imageId)}/${action}`, "POST"),
	deleteGalleryImage: (imageId: string) =>
		request<void>(`/admin/gallery/${id(imageId)}`, "DELETE"),
	reorderGallery: (orderedIds: string[]): Reply<"items", AdminGalleryImage[]> =>
		request("/admin/gallery/reorder", "POST", { orderedIds }),
};
