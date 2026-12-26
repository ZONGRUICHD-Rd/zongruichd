<script lang="ts">
import { authApi } from "@utils/api-client";
import { formatDateTime } from "@utils/date-utils";
import type { AdminSession, AuthSession } from "@/types/api";
import { Notice } from "../notice.svelte";
import PageHead from "../parts/PageHead.svelte";
import RecoveryCodes from "../parts/RecoveryCodes.svelte";

let {
	user,
	onchange,
}: { user: AuthSession["user"]; onchange: () => Promise<void> } = $props();

const notice = new Notice();
let sessions: AdminSession[] = $state([]);
let codes: string[] = $state([]);

async function loadSessions() {
	sessions = (await authApi.sessions()).items;
}
notice.run(loadSessions);

/** The fields of a form, by name. The form is emptied once `use` succeeded. */
function submit(use: (values: Record<string, string>) => Promise<string>) {
	return (event: SubmitEvent) => {
		event.preventDefault();
		const form = event.target as HTMLFormElement;
		const values = Object.fromEntries(new FormData(form)) as Record<
			string,
			string
		>;
		notice.run(async () => {
			const done = await use(values);
			form.reset();
			return done;
		});
	};
}

const changePassword = submit(async ({ current, next, again, code }) => {
	if (next !== again) throw new Error("两次输入的新密码不一样。");
	await authApi.changePassword({
		currentPassword: current,
		newPassword: next,
		code: code.trim(),
	});
	await loadSessions();
	return "密码已修改，其他设备上的登录已失效。";
});

const renewCodes = submit(async ({ password, code }) => {
	const body = { password, code: code.trim() };
	({ codes } = await authApi.newRecoveryCodes(body));
	await onchange();
	return "旧的恢复码已作废。";
});

function endOthers() {
	notice.run(async () => {
		await authApi.endOtherSessions();
		await loadSessions();
		return "其他设备已退出。";
	});
}
</script>

<PageHead title="账号安全" {notice} />
<form class="card-base px-6 py-5 grid md:grid-cols-2 gap-4" onsubmit={changePassword}>
    <h2 class="title-mark md:col-span-2">修改密码</h2>
    <input type="hidden" autocomplete="username" value={user?.username}>
    <label class="text-sm text-50">当前密码<input class="field" type="password" name="current" autocomplete="current-password" required></label>
    <label class="text-sm text-50">验证码<input class="field" name="code" inputmode="numeric" autocomplete="one-time-code" required></label>
    <label class="text-sm text-50">新密码，至少 12 个字符<input class="field" type="password" name="next" autocomplete="new-password" minlength="12" required></label>
    <label class="text-sm text-50">再输一次新密码<input class="field" type="password" name="again" autocomplete="new-password" required></label>
    <button type="submit" class="button-solid justify-self-start" disabled={notice.busy}>修改密码</button>
</form>
<section class="card-base px-6 py-5">
    <h2 class="title-mark">恢复码</h2>
    <p class="mt-2 text-75">还剩 {user?.recoveryCodesLeft ?? 0} 条。重新生成后，旧的全部作废。</p>
    {#if codes.length > 0}
        <p class="mt-2 text-75">新的恢复码只显示这一次，请马上保存。</p>
        <RecoveryCodes {codes} />
    {:else}
        <form class="grid md:grid-cols-2 gap-4 mt-3" onsubmit={renewCodes}>
            <label class="text-sm text-50">密码<input class="field" type="password" name="password" autocomplete="current-password" required></label>
            <label class="text-sm text-50">验证码<input class="field" name="code" inputmode="numeric" autocomplete="one-time-code" required></label>
            <button type="submit" class="button justify-self-start" disabled={notice.busy}>重新生成</button>
        </form>
    {/if}
</section>
<section class="card-base px-6 py-5">
    <h2 class="title-mark mb-2">登录中的设备</h2>
    <ul>
        {#each sessions as session (session.id)}
            <li class="py-2 flex flex-wrap gap-x-4 text-75 border-b border-dashed border-[var(--line-divider)] last:border-b-0">
                <span>{formatDateTime(session.createdAt)} 登录</span>
                <span class="text-50">最近使用 {formatDateTime(session.lastSeenAt)}，{formatDateTime(session.expiresAt)} 到期</span>
                {#if session.current}<span class="ml-auto text-[var(--primary)] font-medium">这台设备</span>{/if}
            </li>
        {/each}
    </ul>
    {#if sessions.length > 1}<button type="button" class="button mt-3" disabled={notice.busy} onclick={endOthers}>让其他设备退出</button>{/if}
</section>
<section class="card-base px-6 py-5">
    <h2 class="title-mark mb-2">忘记密码或丢了验证器</h2>
    <p class="text-75">在服务器上运行下面的命令，会清空密码和验证器，并给出一条新的设置链接。</p>
    <code class="block mt-3 rounded-lg px-4 py-3 bg-[var(--codeblock-bg)] text-white/80">sudo zongrui-admin reset-admin {user?.username}</code>
</section>
