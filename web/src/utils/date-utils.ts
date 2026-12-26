// One timezone for every reader, so the server and the browser always agree on
// which day an article came out.
const day = new Intl.DateTimeFormat("sv-SE", {
	timeZone: "Asia/Shanghai",
	year: "numeric",
	month: "2-digit",
	day: "2-digit",
});
const minute = new Intl.DateTimeFormat("sv-SE", {
	timeZone: "Asia/Shanghai",
	dateStyle: "short",
	timeStyle: "short",
});

/** 2026-12-27 */
export function formatDate(value: string): string {
	return day.format(new Date(value));
}

/** 2026-12-27 09:30 */
export function formatDateTime(value: string): string {
	return minute.format(new Date(value));
}
