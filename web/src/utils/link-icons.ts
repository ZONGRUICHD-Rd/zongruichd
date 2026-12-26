const brands: Record<string, string> = {
	"t.me": "telegram",
	"telegram.me": "telegram",
	"x.com": "x-twitter",
	"twitter.com": "x-twitter",
	"github.com": "github",
	"gitlab.com": "gitlab",
	"steamcommunity.com": "steam",
	"store.steampowered.com": "steam",
	"bilibili.com": "bilibili",
	"space.bilibili.com": "bilibili",
	"youtube.com": "youtube",
	"zhihu.com": "zhihu",
	"weibo.com": "weibo",
	"instagram.com": "instagram",
	"discord.gg": "discord",
	"discord.com": "discord",
	"linkedin.com": "linkedin",
	"reddit.com": "reddit",
};

/** An icon for a contact link, going by where it leads. */
export function iconFor(href: string): string {
	if (href.startsWith("mailto:"))
		return "material-symbols:mail-outline-rounded";
	const host = URL.parse(href)?.hostname.replace(/^www\./, "") ?? "";
	return brands[host]
		? `fa6-brands:${brands[host]}`
		: "material-symbols:link-rounded";
}
