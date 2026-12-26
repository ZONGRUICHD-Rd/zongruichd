<script lang="ts">
import "@fontsource-variable/jetbrains-mono";
import Icon from "@iconify/svelte";
import { Editor } from "@tiptap/core";
import { Placeholder } from "@tiptap/extensions";
import StarterKit from "@tiptap/starter-kit";
import { onMount } from "svelte";
import type { RichDocument } from "@/types/api";
import Dialog from "./Dialog.svelte";
import { FigureImage } from "./figure-image";
import MediaPicker from "./MediaPicker.svelte";

let {
	content,
	vertical = false,
	onchange,
}: {
	/** What to start with; replace it later with `setContent`. */
	content: RichDocument;
	vertical?: boolean;
	onchange: (content: RichDocument) => void;
} = $props();

let slot: HTMLElement;
let editor: Editor | undefined = $state.raw();
let transactions = $state(0);

onMount(() => {
	const created = new Editor({
		element: slot,
		content,
		extensions: [
			// Only what the API accepts.
			StarterKit.configure({
				heading: { levels: [2, 3] },
				link: { openOnClick: false, defaultProtocol: "https" },
			}),
			Placeholder.configure({ placeholder: "开始写正文…" }),
			FigureImage,
		],
		editorProps: {
			attributes: {
				class:
					"prose dark:prose-invert prose-base !max-w-none custom-md min-h-[24rem] outline-0",
				"aria-label": "正文",
			},
		},
		onUpdate: () => onchange(created.getJSON() as RichDocument),
		onTransaction: () => {
			transactions++;
		},
	});
	editor = created;
	return () => created.destroy();
});

export function setContent(next: RichDocument) {
	editor?.commands.setContent(next, { emitUpdate: false });
}

type Tool = {
	name: string;
	icon: string;
	run: () => void;
	active?: [string, object?];
	off?: boolean;
};
const chain = () => (editor as Editor).chain().focus();
const tools: (Tool | null)[] = $derived.by(() => {
	void transactions;
	if (!editor) return [];
	return [
		{
			name: "二级标题",
			icon: "material-symbols:format-h2-rounded",
			active: ["heading", { level: 2 }],
			run: () => chain().toggleHeading({ level: 2 }).run(),
		},
		{
			name: "三级标题",
			icon: "material-symbols:format-h3-rounded",
			active: ["heading", { level: 3 }],
			run: () => chain().toggleHeading({ level: 3 }).run(),
		},
		null,
		{
			name: "粗体",
			icon: "material-symbols:format-bold-rounded",
			active: ["bold"],
			run: () => chain().toggleBold().run(),
		},
		{
			name: "斜体",
			icon: "material-symbols:format-italic-rounded",
			active: ["italic"],
			run: () => chain().toggleItalic().run(),
		},
		{
			name: "下划线",
			icon: "material-symbols:format-underlined-rounded",
			active: ["underline"],
			run: () => chain().toggleUnderline().run(),
		},
		{
			name: "删除线",
			icon: "material-symbols:format-strikethrough-rounded",
			active: ["strike"],
			run: () => chain().toggleStrike().run(),
		},
		{
			name: "行内代码",
			icon: "material-symbols:code-rounded",
			active: ["code"],
			run: () => chain().toggleCode().run(),
		},
		{
			name: "链接",
			icon: "material-symbols:link-rounded",
			active: ["link"],
			run: editLink,
		},
		null,
		{
			name: "无序列表",
			icon: "material-symbols:format-list-bulleted-rounded",
			active: ["bulletList"],
			run: () => chain().toggleBulletList().run(),
		},
		{
			name: "有序列表",
			icon: "material-symbols:format-list-numbered-rounded",
			active: ["orderedList"],
			run: () => chain().toggleOrderedList().run(),
		},
		{
			name: "引用",
			icon: "material-symbols:format-quote-rounded",
			active: ["blockquote"],
			run: () => chain().toggleBlockquote().run(),
		},
		{
			name: "代码块",
			icon: "material-symbols:code-blocks-outline-rounded",
			active: ["codeBlock"],
			run: editCode,
		},
		{
			name: "分隔线",
			icon: "material-symbols:horizontal-rule-rounded",
			run: () => chain().setHorizontalRule().run(),
		},
		{
			name: "图片",
			icon: "material-symbols:image-outline-rounded",
			active: ["figureImage"],
			run: editFigure,
		},
		null,
		{
			name: "撤销",
			icon: "material-symbols:undo-rounded",
			off: !editor.can().undo(),
			run: () => chain().undo().run(),
		},
		{
			name: "重做",
			icon: "material-symbols:redo-rounded",
			off: !editor.can().redo(),
			run: () => chain().redo().run(),
		},
	];
});

function editLink() {
	const href = prompt(
		"链接地址，留空就移除链接",
		editor?.getAttributes("link").href ?? "https://",
	);
	if (href === null) return;
	const link = chain().extendMarkRange("link");
	if (href.trim()) link.setLink({ href: href.trim() }).run();
	else link.unsetLink().run();
}

/** A new block asks for its language; an existing one turns back into text. */
function editCode() {
	if (editor?.isActive("codeBlock")) {
		chain().toggleCodeBlock().run();
		return;
	}
	const language = prompt("代码语言，例如 rust、bash；可以留空", "");
	if (language === null) return;
	const name = language.trim().toLowerCase();
	chain()
		.toggleCodeBlock(name ? { language: name } : undefined)
		.run();
}

const blank = { src: "", alt: "", caption: "", align: "center", width: 100 };
let figure = $state({ ...blank });
let figureOpen = $state(false);
let picking = $state(false);
let editing = $state(false);

function editFigure() {
	editing = editor?.isActive("figureImage") ?? false;
	figure = {
		...blank,
		...(editing ? editor?.getAttributes("figureImage") : {}),
	};
	figureOpen = true;
}

function saveFigure(event: SubmitEvent) {
	event.preventDefault();
	const attrs = $state.snapshot(figure);
	if (editing) chain().updateAttributes("figureImage", attrs).run();
	else chain().insertContent({ type: "figureImage", attrs }).run();
	figureOpen = false;
}
</script>

<div class="sticky top-0 z-10 flex flex-wrap items-center gap-0.5 py-2 bg-[var(--card-bg)] border-b border-dashed border-[var(--line-divider)]" role="toolbar" aria-label="正文格式">
    {#each tools as tool}
        {#if tool}
            <button type="button" title={tool.name} aria-label={tool.name} disabled={tool.off} onclick={tool.run}
                    aria-pressed={tool.active && editor?.isActive(...tool.active)}
                    class="btn-plain h-9 w-9 rounded-lg disabled:opacity-30 aria-pressed:bg-[var(--btn-plain-bg-hover)] aria-pressed:text-[var(--primary)]">
                <Icon icon={tool.icon} class="text-xl"></Icon>
            </button>
        {:else}
            <span class="w-3"></span>
        {/if}
    {/each}
</div>
<div class={["pt-4 rich-editor", vertical && "vertical-text"]} bind:this={slot}></div>

<Dialog title={editing ? "修改图片" : "插入图片"} bind:open={figureOpen}>
    <form class="flex flex-col gap-4" onsubmit={saveFigure}>
        <div class="flex items-center gap-3">
            {#if figure.src}<img src={figure.src} alt="" class="h-24 rounded-lg object-cover">{/if}
            <button type="button" class="button" onclick={() => { picking = true; }}>{figure.src ? "换一张" : "选择图片"}</button>
        </div>
        <label class="text-sm text-50">图片里有什么（读屏软件会读出来，纯装饰可以留空）
            <input class="field" bind:value={figure.alt} maxlength="160">
        </label>
        <label class="text-sm text-50">图注
            <input class="field" bind:value={figure.caption} maxlength="240">
        </label>
        <div class="grid grid-cols-2 gap-4">
            <label class="text-sm text-50">对齐
                <select class="field" bind:value={figure.align}>
                    <option value="start">靠左</option><option value="center">居中</option><option value="end">靠右</option>
                </select>
            </label>
            <label class="text-sm text-50">宽度
                <select class="field" bind:value={figure.width}>
                    {#each [33, 50, 75, 100] as width}<option value={width}>{width}%</option>{/each}
                </select>
            </label>
        </div>
        <button type="submit" class="button-solid self-end" disabled={!figure.src}>{editing ? "修改" : "插入"}</button>
    </form>
</Dialog>
<MediaPicker bind:open={picking} onpick={(url) => { figure.src = url; }} />

<style>
.rich-editor :global(.is-editor-empty:first-child::before) {
    content: attr(data-placeholder);
    float: left;
    height: 0;
    opacity: 0.4;
    pointer-events: none;
}
.rich-editor :global(img) {
    cursor: default;
}
.rich-editor :global(figcaption:empty) {
    display: none;
}
.rich-editor :global(.ProseMirror-selectednode) {
    outline: 2px solid var(--primary);
    outline-offset: 4px;
    border-radius: 0.75rem;
}
.rich-editor :global(pre) {
    background: var(--codeblock-bg);
    border-radius: 0.75rem;
}
.rich-editor :global(pre code) {
    background: none;
    color: inherit;
    padding: 0;
}
</style>
