import type { Text } from "@/i18n";
import type { ServiceStatus } from "@/types/api";

export const DAYS = 90;
export const DAYS_ON_PHONE = 30;
export type Bar = { kind: "none" | "up" | "partial" | "down"; tip: string };

export function duration(text: Text, minutes: number) {
	return text.duration(Math.floor(minutes / 60), minutes % 60);
}

/** Rounded down: 100% means that no check failed. */
export const percent = (uptime: number) =>
	uptime === 1 ? "100" : (Math.floor(uptime * 10_000) / 100).toFixed(2);

/**
 * One bar for each day, the last one today. A bar for several services has the
 * colour of the worst of them. There is a check a minute, so failures are
 * minutes.
 */
export function bars(
	text: Text,
	today: string,
	services: ServiceStatus[],
): Bar[] {
	const found = services.map((service) => ({
		name: service.name,
		days: new Map(service.days.map((day) => [day.date, day])),
	}));
	return Array.from({ length: DAYS }, (_, index) => {
		const day = new Date(`${today}T00:00:00Z`);
		day.setUTCDate(day.getUTCDate() - (DAYS - 1 - index));
		const date = day.toISOString().slice(0, 10);
		const records = found.flatMap(({ name, days }) => {
			const record = days.get(date);
			return record ? [{ name, ...record }] : [];
		});
		if (records.length === 0)
			return { kind: "none", tip: `${date}  ${text.noRecord}` };
		const failed = records.filter((record) => record.failures > 0);
		if (failed.length === 0)
			return { kind: "up", tip: `${date}  ${text.noOutage}` };
		const lines = failed.map((record) => {
			const lost = text.outageOf(duration(text, record.failures));
			return services.length > 1 ? `${record.name}  ${lost}` : lost;
		});
		const worst = Math.max(
			...failed.map((record) => record.failures / record.checks),
		);
		return {
			kind: worst < 0.05 ? "partial" : "down",
			tip:
				services.length > 1
					? [date, ...lines].join("\n")
					: `${date}  ${lines[0]}`,
		};
	});
}

/** The state of several services, and the share of their checks that passed. */
export function together(services: ServiceStatus[]) {
	const states = new Set(services.map((service) => service.state));
	const days = services.flatMap((service) => service.days);
	const checks = days.reduce((sum, day) => sum + day.checks, 0);
	const failures = days.reduce((sum, day) => sum + day.failures, 0);
	const state = states.has("down")
		? states.size > 1
			? ("partial" as const)
			: ("down" as const)
		: states.has("unknown")
			? ("unknown" as const)
			: ("up" as const);
	return { state, uptime: checks ? (checks - failures) / checks : null };
}
