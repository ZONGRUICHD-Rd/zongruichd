import { Node } from "@tiptap/core";

const ALIGN = ["start", "center", "end"];
const WIDTH = [33, 50, 75, 100];

const alignOf = (value: unknown) =>
	ALIGN.includes(value as string) ? value : "center";
const widthOf = (value: unknown) =>
	WIDTH.includes(Number(value)) ? Number(value) : 100;

/** An image with a caption. The API knows it under the same name. */
export const FigureImage = Node.create({
	name: "figureImage",
	group: "block",
	atom: true,
	draggable: true,

	addAttributes() {
		return {
			src: { default: null },
			alt: { default: "" },
			caption: { default: "" },
			align: { default: "center" },
			width: { default: 100 },
		};
	},

	parseHTML() {
		return [
			{
				tag: "figure[data-figure-image]",
				getAttrs: (node) => ({
					src: node.querySelector("img")?.getAttribute("src"),
					alt: node.querySelector("img")?.getAttribute("alt") ?? "",
					caption: node.querySelector("figcaption")?.textContent ?? "",
					align: alignOf(node.dataset.align),
					width: widthOf(node.dataset.width),
				}),
			},
		];
	},

	renderHTML({ node }) {
		const { src, alt, caption, align, width } = node.attrs;
		return [
			"figure",
			{
				"data-figure-image": "",
				"data-align": alignOf(align),
				"data-width": widthOf(width),
			},
			["img", { src, alt }],
			["figcaption", {}, caption || ""],
		];
	},
});
