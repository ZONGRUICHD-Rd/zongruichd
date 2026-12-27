<script lang="ts">
import Icon from "@iconify/svelte";
import { text } from "@/i18n/client";

const MODES = [
	{
		id: "auto",
		name: text.auto,
		icon: "material-symbols:contrast",
	},
	{
		id: "light",
		name: text.light,
		icon: "material-symbols:wb-sunny-outline-rounded",
	},
	{
		id: "dark",
		name: text.dark,
		icon: "material-symbols:dark-mode-outline-rounded",
	},
];

const stored = MODES.findIndex(
	(mode) => mode.id === localStorage.getItem("theme"),
);
let current = $state(Math.max(0, stored));
const mode = $derived(MODES[current]);

function next() {
	current = (current + 1) % MODES.length;
	localStorage.setItem("theme", MODES[current].id);
	// public/theme.js listens to this.
	const apply = () => dispatchEvent(new Event("zr:theme"));
	const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
	// One theme fades into the other.
	if (document.startViewTransition && !still) {
		// A second click cuts the first change short.
		document.startViewTransition(apply).ready.catch(() => {});
	} else {
		apply();
	}
}
</script>

<button type="button" class="icon-button" aria-label={text.appearance(mode.name)} title={text.appearance(mode.name)} onclick={next}>
    {#key mode.id}<span class="turn"><Icon icon={mode.icon}></Icon></span>{/key}
</button>
