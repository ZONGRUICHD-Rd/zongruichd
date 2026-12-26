export const STATUS: Record<string, string> = {
	draft: "草稿",
	scheduled: "定时发布",
	published: "已发布",
	archived: "已归档",
	visible: "显示中",
	hidden: "已隐藏",
	deleted: "已删除",
};

export const REVISION_REASON: Record<string, string> = {
	manual: "手动保存",
	autosave: "自动保存",
	seed: "初始内容",
	publish: "发布",
	"scheduled-publish": "定时发布",
	schedule: "设定发布时间",
	unpublish: "撤回为草稿",
	archive: "归档",
	restore: "恢复旧版",
};

export const IMAGE_TYPES = "image/jpeg,image/png,image/webp";

export const toSlug = (text: string) =>
	text
		.toLowerCase()
		.replace(/[^a-z0-9-]/g, "-")
		.replace(/-+/g, "-");

export function formatBytes(size: number) {
	if (size < 1024 * 1024) return `${Math.ceil(size / 1024)} KB`;
	return `${(size / 1024 / 1024).toFixed(1)} MB`;
}

/** The value a `datetime-local` field shows for a time from the API. */
export function toLocalInput(time: string | null) {
	if (!time) return "";
	const date = new Date(time);
	date.setMinutes(date.getMinutes() - date.getTimezoneOffset());
	return date.toISOString().slice(0, 16);
}
