<script lang="ts">
import Icon from "@iconify/svelte";
import { adminApi } from "@utils/api-client";
import { formatDateTime } from "@utils/date-utils";
import { onMount } from "svelte";
import type { AdminMonitor, MonitorInput } from "@/types/api";
import { Notice } from "../notice.svelte";
import Dialog from "../parts/Dialog.svelte";
import PageHead from "../parts/PageHead.svelte";
import { fill } from "../translations";

const notice = new Notice();
const problem = new Notice();
let items: AdminMonitor[] = $state.raw([]);
let open = $state(false);
let editing: string | null = $state(null);

const STATES = { up: "正常", down: "中断", unknown: "等待检查" };
const PROBLEMS: Record<string, string> = {
	"cannot connect": "连不上",
	"no answer": "没有响应",
	"timed out": "超时",
	"no greeting": "没有收到开头",
	"unexpected greeting": "收到的开头不对",
	"cannot ask systemd": "无法查询 systemd",
	inactive: "未运行",
	failed: "运行失败",
};
const KINDS = {
	http: {
		target: "网址",
		example: "https://example.com/",
		expect: "视为正常的状态码，例如 200,401；留空则 400 以下都算正常",
	},
	tcp: {
		target: "主机:端口",
		example: "127.0.0.1:25",
		expect: "连接后应收到的开头，例如 220；留空则能连上就算正常",
	},
	unit: { target: "服务名", example: "nginx.service", expect: "" },
};
const monitorText = () => ({ name: "", group: "" });
const blank = () =>
	fill(
		{
			name: "",
			group: items.at(-1)?.group ?? "",
			kind: "http" as MonitorInput["kind"],
			target: "",
			expect: "",
			isPublic: false,
		},
		monitorText,
	);
let form = $state(blank());

async function load() {
	items = (await adminApi.monitors()).items;
}
notice.run(load);

// The checks run once a minute.
onMount(() => {
	const timer = setInterval(() => {
		if (!document.hidden && !notice.busy) load().catch(() => {});
	}, 20_000);
	return () => clearInterval(timer);
});

function edit(monitor: AdminMonitor | null) {
	editing = monitor?.id ?? null;
	if (monitor) {
		const { name, group, kind, target, expect, isPublic, translations } =
			monitor;
		form = fill(
			{ name, group, kind, target, expect, isPublic, translations },
			monitorText,
		);
	} else {
		form = blank();
	}
	problem.say("");
	open = true;
}

function save(event: SubmitEvent) {
	event.preventDefault();
	problem.run(async () => {
		await adminApi.saveMonitor(editing, $state.snapshot(form));
		open = false;
		await load();
		notice.say("已保存，一分钟内会检查。");
	});
}

function remove() {
	const target = editing;
	if (!target || !confirm(`删除「${form.name}」？它的历史记录也会删除。`))
		return;
	problem.run(async () => {
		await adminApi.deleteMonitor(target);
		open = false;
		await load();
	});
}

function move(index: number, by: number) {
	const ids = items.map((item) => item.id);
	[ids[index], ids[index + by]] = [ids[index + by], ids[index]];
	notice.run(async () => {
		items = (await adminApi.reorderMonitors(ids)).items;
	});
}
</script>

<PageHead title="服务监控" {notice}>
    <a href="/status/" target="_blank" class="button">打开状态页</a>
    <button type="button" class="button-solid" onclick={() => edit(null)}>添加服务</button>
</PageHead>
<div class="card-base p-3">
    {#each items as monitor, index (monitor.id)}
        <div class="flex items-center gap-1">
            <button type="button" onclick={() => edit(monitor)} class="btn-plain !justify-start text-left grow min-w-0 gap-3 min-h-14 px-3 py-2 rounded-lg">
                <span class="dot dot--{monitor.state}"></span>
                <span class="min-w-0">
                    <span class="block font-bold truncate">{monitor.name}</span>
                    <span class="block text-sm text-50 truncate">{monitor.group}　{monitor.target}</span>
                </span>
                <span class="ml-auto shrink-0 text-right text-sm">
                    <span class="block">{STATES[monitor.state]}{#if monitor.state === "up"}　{monitor.latencyMs} ms{:else if monitor.state === "down"}　{PROBLEMS[monitor.error] ?? monitor.error.replace("status", "状态码")}{/if}</span>
                    <span class="block text-50">{monitor.isPublic ? "公开" : "仅后台可见"}{#if monitor.checkedAt}　{formatDateTime(monitor.checkedAt)}{/if}</span>
                </span>
            </button>
            <button type="button" aria-label="上移" disabled={index === 0 || notice.busy} class="btn-plain h-9 w-9 rounded-lg disabled:opacity-30" onclick={() => move(index, -1)}><Icon icon="material-symbols:keyboard-arrow-up-rounded" class="text-xl"></Icon></button>
            <button type="button" aria-label="下移" disabled={index === items.length - 1 || notice.busy} class="btn-plain h-9 w-9 rounded-lg disabled:opacity-30" onclick={() => move(index, 1)}><Icon icon="material-symbols:keyboard-arrow-down-rounded" class="text-xl"></Icon></button>
        </div>
    {:else}
        <p class="px-3 py-2 text-50">{notice.busy ? "正在加载…" : "还没有要监控的服务。"}</p>
    {/each}
</div>

<Dialog title={editing ? "编辑服务" : "添加服务"} bind:open wide>
    <form class="grid md:grid-cols-3 gap-4" onsubmit={save}>
        <label class="text-sm text-50">名称<input class="field" bind:value={form.name} maxlength="60" required></label>
        <label class="text-sm text-50">名称（繁體）<input class="field" bind:value={form.translations["zh-Hant"].name} placeholder={form.name} maxlength="60"></label>
        <label class="text-sm text-50">名称（English）<input class="field" bind:value={form.translations.en.name} placeholder={form.name} maxlength="60"></label>
        <label class="text-sm text-50">分组<input class="field" bind:value={form.group} maxlength="60" required></label>
        <label class="text-sm text-50">分组（繁體）<input class="field" bind:value={form.translations["zh-Hant"].group} placeholder={form.group} maxlength="60"></label>
        <label class="text-sm text-50">分组（English）<input class="field" bind:value={form.translations.en.group} placeholder={form.group} maxlength="60"></label>
        <label class="text-sm text-50">检查方式
            <select class="field" bind:value={form.kind}>
                <option value="http">网页（HTTP）</option>
                <option value="tcp">端口（TCP）</option>
                <option value="unit">系统服务（systemd）</option>
            </select>
        </label>
        <label class="text-sm text-50 md:col-span-2">{KINDS[form.kind].target}<input class="field" bind:value={form.target} placeholder={KINDS[form.kind].example} maxlength="300" required></label>
        {#if KINDS[form.kind].expect}<label class="text-sm text-50 md:col-span-3">{KINDS[form.kind].expect}<input class="field" bind:value={form.expect} maxlength="60"></label>{/if}
        <label class="flex items-center gap-2 md:col-span-3"><input type="checkbox" bind:checked={form.isPublic}>在公开的状态页显示名称和状态（检查的地址不会公开）</label>
        {#if problem.text}<p class="md:col-span-3 text-[var(--danger)]" role="alert">{problem.text}</p>{/if}
        <div class="md:col-span-3 flex flex-wrap gap-2">
            {#if editing}<button type="button" class="button !text-[var(--danger)]" disabled={problem.busy} onclick={remove}>删除</button>{/if}
            <button type="submit" class="button-solid ml-auto" disabled={problem.busy}>保存</button>
        </div>
    </form>
</Dialog>
