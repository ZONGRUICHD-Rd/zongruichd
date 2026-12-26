// Gives the HTML of an article what Fuwari's Markdown pipeline would have:
// heading anchors, sections for the table of contents and highlighted code.
import { pluginCollapsibleSections } from "@expressive-code/plugin-collapsible-sections";
import { pluginLineNumbers } from "@expressive-code/plugin-line-numbers";
import type { MarkdownHeading } from "astro";
import type { Element, ElementContent, Root } from "hast";
import rehypeAutolinkHeadings from "rehype-autolink-headings";
import rehypeExpressiveCode, {
	type RehypeExpressiveCodeOptions,
} from "rehype-expressive-code";
import rehypeParse from "rehype-parse";
import rehypeSlug from "rehype-slug";
import rehypeStringify from "rehype-stringify";
import { type Plugin, unified } from "unified";
import { visit } from "unist-util-visit";
import { pluginCustomCopyButton } from "../plugins/expressive-code/custom-copy-button";
import { pluginLanguageBadge } from "../plugins/expressive-code/language-badge";

const codeOptions: RehypeExpressiveCodeOptions = {
	themes: ["github-dark"],
	plugins: [
		pluginCollapsibleSections(),
		pluginLineNumbers(),
		pluginLanguageBadge(),
		pluginCustomCopyButton(),
	],
	defaultProps: {
		wrap: true,
		overridesByLang: {
			shellsession: {
				showLineNumbers: false,
			},
		},
	},
	styleOverrides: {
		codeBackground: "var(--codeblock-bg)",
		borderRadius: "0.75rem",
		borderColor: "none",
		codeFontSize: "0.875rem",
		codeFontFamily:
			"'JetBrains Mono Variable', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'Courier New', monospace",
		codeLineHeight: "1.5rem",
		frames: {
			editorBackground: "var(--codeblock-bg)",
			terminalBackground: "var(--codeblock-bg)",
			terminalTitlebarBackground: "var(--codeblock-topbar-bg)",
			editorTabBarBackground: "var(--codeblock-topbar-bg)",
			editorActiveTabBackground: "none",
			editorActiveTabIndicatorBottomColor: "var(--primary)",
			editorActiveTabIndicatorTopColor: "none",
			editorTabBarBorderBottomColor: "var(--codeblock-topbar-bg)",
			terminalTitlebarBorderBottomColor: "none",
		},
		textMarkers: {
			delHue: "0",
			insHue: "180",
			markHue: "250",
		},
	},
	frames: {
		showCopyToClipboardButton: false,
	},
};

const depthOf = (node: ElementContent) =>
	node.type === "element" && /^h[1-6]$/.test(node.tagName)
		? Number(node.tagName[1])
		: 0;

/** Wraps every heading and what follows it, up to the next one of its rank. */
function sectionize(nodes: ElementContent[]): ElementContent[] {
	const result: ElementContent[] = [];
	for (let start = 0; start < nodes.length; ) {
		const depth = depthOf(nodes[start]);
		if (!depth) {
			result.push(nodes[start++]);
			continue;
		}
		let end = start + 1;
		while (
			end < nodes.length &&
			(!depthOf(nodes[end]) || depthOf(nodes[end]) > depth)
		) {
			end++;
		}
		result.push({
			type: "element",
			tagName: "section",
			properties: {},
			children: [
				nodes[start],
				...sectionize(nodes.slice(start + 1, end)),
			] as ElementContent[],
		});
		start = end;
	}
	return result;
}

function textOf(node: Element): string {
	let text = "";
	visit(node, "text", (child) => {
		text += child.value;
	});
	return text;
}

const collectHeadings: Plugin<[], Root> = () => (tree, file) => {
	const nodes = tree.children as ElementContent[];
	file.data.headings = nodes
		.filter((node) => node.type === "element")
		.filter((node) => depthOf(node))
		.map((node) => ({
			depth: depthOf(node),
			slug: String(node.properties.id),
			text: textOf(node),
		}));
	tree.children = sectionize(nodes);
};

/** Expressive Code adds scripts for features that are switched off here. */
const dropScripts: Plugin<[], Root> = () => (tree) => {
	visit(tree, "element", (node, index, parent) => {
		if (node.tagName !== "script" || !parent || index === undefined) return;
		parent.children.splice(index, 1);
		return index;
	});
};

const processor = unified()
	.use(rehypeParse, { fragment: true })
	.use(rehypeSlug)
	.use(collectHeadings)
	.use(rehypeAutolinkHeadings, {
		behavior: "append",
		properties: { className: ["anchor"], ariaLabel: "本节链接" },
		content: {
			type: "element",
			tagName: "span",
			properties: { className: ["anchor-icon"] },
			children: [{ type: "text", value: "#" }],
		},
	})
	.use(rehypeExpressiveCode, codeOptions)
	.use(dropScripts)
	.use(rehypeStringify);

export type ProcessedArticle = { html: string; headings: MarkdownHeading[] };

const CACHED = 200;
const cache = new Map<string, Promise<ProcessedArticle>>();

/** `key` must change with the content. */
export function processArticle(
	key: string,
	html: string,
): Promise<ProcessedArticle> {
	const known = cache.get(key);
	if (known) return known;
	const result = processor.process(html).then((file) => ({
		html: String(file),
		headings: (file.data.headings ?? []) as MarkdownHeading[],
	}));
	result.catch(() => cache.delete(key));
	cache.set(key, result);
	const oldest = cache.keys().next().value;
	if (cache.size > CACHED && oldest) cache.delete(oldest);
	return result;
}
